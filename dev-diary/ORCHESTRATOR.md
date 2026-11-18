# Orchestrator

How the orchestrator runs the work in this repository. Workers read `../AGENTS.md`. The task rules are in [`README.md`](README.md). This file covers what only the orchestrator does.

**Process:** one agent per task. The orchestrator gives each task to a single agent, validates the result itself, and lands it or sends the same agent back. After a wave lands, one review agent per phase re-verifies every Done-when and exit criterion, cross-checks frozen contracts against their implementations, and hunts doc-vs-code drift, fixture gaps and untested paths. Small fixes (docs, tests, fixtures) land on the review branch; structural findings become new tasks. Every finding, including a low one, names the future task that owns it or is fixed before the task closes; a finding with neither blocks the close.

The orchestrator is the one session the user talks to. It picks tasks, dispatches agents, validates and lands their work, and keeps the board true. It does not write product code.

---

## Two roles

| Role | Does | Never does |
|---|---|---|
| **Orchestrator** | Picks tasks. Dispatches implementers. Validates every result itself. Lands commits on `main`. Updates the status board and handoff log. Fixes documentation itself. Asks the user for decisions. | Implement a task. Land work it hasn't validated. Treat an agent's message as the user's approval. Send a Carbon prompt the user hasn't approved. |
| **Implementation** | Builds the task inside its `owns` paths, on its own branch in its own worktree. Sets its task to `in-review`. Reports. | Mark its task `done`. Edit `dev-diary/README.md`. Touch files outside `owns`. |

When validation finds a problem, the same implementer gets it back with the evidence. The orchestrator fixes only documentation itself: markdown under `dev-diary/` or `docs/`, `README.md`, `AGENTS.md`, or a comment that does not describe behaviour. Anything that touches behaviour, a contract, a test or a fixture goes back to the implementer.

---

## Worktrees and multiple orchestrators

More than one orchestrator session may work on this repository at once, sharing one local clone. These rules keep them from landing, closing or deleting each other's work.

**Where worktrees live.** Every task worktree is under `.claude/worktrees/` in the repository (gitignored), so `git worktree list` from any session shows all of them.
- A Claude subagent dispatched with `isolation: worktree` gets `.claude/worktrees/agent-<id>` on branch `worktree-agent-<id>` automatically.
- Any other worktree (another harness, a review pass) is made by hand from the claim commit: `git worktree add -b <orc>/<task> .claude/worktrees/<orc>-<task> <claim-commit>`, for example branch `opus-a/t1.6` at `.claude/worktrees/opus-a-t1.6`.
- Never put a task worktree in `/tmp`, a session scratchpad or outside the repository. The only exception is the orchestrator's own throwaway validation checkout (a detached worktree used to run a probe), which may sit in its scratchpad and is removed in the same step that made it.

**Orchestrator names.** Each orchestrator session takes a short, stable name for its whole life (for example `opus-a`, `zcode`, `beam`). It signs every handoff-log entry it writes, as "(orchestrator `<orc>`)", and every claim, as `status: claimed:<agent>@<orc>`.

**Claims are the lock.**
- Before picking, re-read `main`: `git log --oneline -5` and the task's status line. Another session may have moved since you last looked.
- Claim on `main` and commit the claim at once, before dispatching. Two sessions must never dispatch the same task.
- A task claimed by another orchestrator is theirs. Do not dispatch, validate, land, close or reopen it, unless the user hands it to you in chat; record the handover in the handoff log.

**Landing.**
- Fast-forward only: `git merge --ff-only`. Never a merge commit, including for review branches.
- Rebase onto the latest `main` immediately before the fast-forward. If `main` moved while your gate ran, rebase and run the gate again.
- Close a task only after validation and, once a wave lands, the phase's review pass. Closing first and reopening later (as happened with T1.1a and T1.6) is not allowed.
- Pushing `main` is the user's call, every time.

**One writer on the main checkout at a time.** Every orchestrator shares the same `main` working tree, so landing and diary commits race: one session's uncommitted diary edits can end up inside another's commit. Wrap every write to the main checkout in an exclusive lock, held from the first edit to the commit:
```
exec 9>.git/clarity-main.lock && flock -w 300 9   # then edit, merge, gate and commit; the lock drops when the shell exits
```
Before editing, `git status --short` must be clean. If it isn't, another session is mid-write: wait, never commit its files. Commit only the paths you edited (`git add <paths>`, never `git add -A dev-diary`).

**Cleanup.**
- An orchestrator removes only the worktrees and branches of tasks it claimed, and only after `git cherry main <branch>` shows no `+` lines and the worktree is clean.
- The Claude harness locks a subagent's worktree (`claude agent <id> (pid …)`), and a stopped agent can leave the lock behind. Unlock only when that pid is your own session's process or no longer exists; otherwise ask the user.
- At the end of each wave, run `git worktree list` and account for every entry: in flight, or removed. Nothing is left unexplained.

---

## The loop

### 1. Pick

A task is **ready** when its status is `not-started`, every task in `requires` is `done`, and it is not `blocked` or `held`.

- Prefer ★ tasks on the critical path. T2.3 depends on a live lab account: check T0.1's current state before scheduling it.
- Run ready tasks in parallel when their `owns` paths do not overlap.
- If a task names a decision as the user's, ask the user before dispatching, with options and a recommendation.
- Order work by `requires` only: no dates, windows or target days in the dev-diary. Deadlines and account expiries live in product.md and the hackathon brief.

### 2. Prepare

- `main` is clean, and `./tools/check.sh` passes in the main checkout (once T0.2 has landed; before that, `cargo test --workspace`).
- Set the task to `status: claimed:<agent>@<orc>` on `main` and commit; another session reads the claim to see the task is taken.
- The user assigns the agent and the model for each task.

### 3. Dispatch

Always in the background, always in its own worktree under `.claude/worktrees/` (`isolation: worktree` for Claude subagents; see Worktrees and multiple orchestrators for anything else). If the repository has no remote yet, or local `main` is ahead of it, tell the worker in the brief to move its new branch to the brief's commit before starting, and to stop if it can't. Use the brief template below. A worker starts cold, so the brief carries everything it needs.

### 4. Validate: never trust the report

When the implementer reports, the orchestrator checks for itself:
- every **Done when** clause is met, each with evidence the orchestrator has seen;
- the diff: the branch holds only the task's `owns` paths and its own status lines, and does what the task says;
- the gate passes in the worktree;
- no key, token or ADC content is in any file (see Secrets);
- for a task that records fixtures or prompts, an offline replay from the branch gives what the report says;
- for a `b` task, the live transcript is in the report, the spend is recorded, and the recording matches the committed test;
- for any change to `core/`, the invariant tests pass and none was weakened;
- every finding names the future task that owns it or is fixed before close.

Short of the task, it goes back to the same implementer, or the task is split (`T1.5a`) and recorded. It is never landed as done.

### 4a. Agents stopped by a usage limit

An agent that stops because of a usage or rate limit is resumed, the same agent with its context intact (SendMessage for a Claude subagent), as soon as the limit resets. The orchestrator does this without waiting for the user (user instruction).
- Record the stop in the handoff log: the task, the agent, and the point where it stopped.
- The resume message is "continue from where you stopped", plus anything that changed on `main` in the meantime.
- A live (`b`) task resumes only from a safe point. Before any model call, the agent checks its run files. A call whose request or response is already on disk is never sent again; a resend needs a new approval.


### 5. Land

In the task's worktree:
1. `git rebase main`. Conflicts in `dev-diary/` status lines are the orchestrator's to resolve, keeping both sides' truth. `Cargo.lock` is regenerated. A conflict in code goes back to the implementer.
2. `./tools/check.sh` passes.

Then in the main checkout:

3. `git merge --ff-only <branch>`.
4. `./tools/check.sh` passes.
5. For a task that wrote recordings (`testdata/`, `lab/runs/`), scan for tokens and the account e-mail, printing only file names.

If step 4 fails, `main` is broken. Record a finding against the task at once and fix it before anything else lands.

### 6. Close

- Set the task to `status: done` in its phase file, and tick its exit criteria only where they are true.
- Update the README status board and add a handoff-log entry at the top. Only the orchestrator edits `dev-diary/README.md`.
- Remove the worktree and delete its branch after `git cherry main <branch>` shows no `+` lines and the worktree is clean. Never remove a worktree with unmerged or uncommitted work; report it instead.
- Record the landing in Lambo with `lambo_record_action`, and every decision with `lambo_derive`: what was decided and why.
- Tell the user what landed, what was found, and what is ready next.

---

## Brief template

```
You are doing task <id> ("<title>") for Clarity. You are in your own worktree of
~/work/clarity, branched from main at <hash>. Commit on your branch. Do not push,
merge, or touch the main checkout.

Read first: AGENTS.md; product.md (<sections>); dev-diary/README.md (Task Pattern,
Developer Guidelines); dev-diary/PHASE-<n>-*.md (<id>, and the tasks it requires);
dev-diary/research/<area>.md; <drafts, fixtures and earlier code to read>.

What to build: <the task, restated with any decisions the user has made since it was
written>. <If the task owns a draft: start from it, check it against every Done-when
clause, and fill the gaps; the draft is not evidence.>
You own: <owns paths>. Touch nothing else.

Hard rules: credentials only through gcloud ADC (tools/env.sh) or the keyring, never
printed or written; no project id hard-coded; <budget and the guard that stops at it,
for a live task>; Carbon only with the prompt quoted in this brief; the safety
invariant is never weakened; plain commit messages with no Co-Authored-By or
Claude/Anthropic attribution; no dates or schedules in the dev-diary.

Prove it: <tests, the gate, the checks this task needs>.

Dev-diary: set <id> to `in-review` in its phase file, and add your notes under the task.
Do not edit dev-diary/README.md; put your handoff-log text in your report.

Report: branch, `git log --oneline main..HEAD`, each Done-when clause with its evidence,
anything unmet, and anything surprising.
```

---

## Secrets and spend

- **Google Cloud is reached through ADC.** The lab account's org bans API keys. `tools/env.sh` (T0.2) selects the gcloud configuration (lab or personal), exports `CLOUDSDK_CONFIG` and `GOOGLE_APPLICATION_CREDENTIALS`, and reads the project id from that configuration. ADC files never enter the repository.
- **Other secrets live in the keyring** as `service <x> account clarity`: `firebase-appcheck-debug`, `android-keystore`, and any later ones. Never in a file. Never committed: `google-services.json`, App Check debug tokens, keystores, ADC files.
- **No secret is ever printed.** Check for leaks with `grep -rlF -- "$VALUE"`, which prints only file names, with the value loaded and never echoed.
- **Every live (`b`) task carries a budget and a guard in its brief.** Run one case first, check its cost from `usageMetadata`, and stop and report if it goes over. The orchestrator keeps the running spend in the handoff log.
- **Carbon:** every prompt sent to `gemini-4-carbon` is shown to the user and approved before the call, quoted verbatim in the brief.
- **The brain's automatic Carbon runs (user decision).** Each automatic run sends a different body, so per-prompt approval cannot work. The user approved the brain's **fixed prompt files once, by hash**:

  | File | sha256 |
  |---|---|
  | `brain/prompts/submissions.md` | `02d14837b7d10d1bd2d7676ebcbfdbe8b78774988459c9d87222e7ae8f4c58e6` |
  | `lab/prompts/system.md` | `16180718f80a6291d6821168a6ddc742737acf3e2f2b9c6ec7f59939e31037e5` |
  | `lab/prompts/distill.md` | `138057a51be255a880f03fa15d7609f43b22a1e29a1796eef4aae968ca7512fd` |
  | `lab/prompts/families.schema.json` | `c5d7655826f787d7d4d9e5387cfaf2898b69ee6cb5e707f09a450bf4d35a1eb0` |
  | `lab/prompts/triage.md` | `a18cc79c08980520e441381778d2bbe675b1661e071f440dc6413c7ef5009802` |

  How it works:
  - An automatic brain run may call Carbon only while the four distiller files (the table's first four rows) match these hashes. The brain checks this before calling (`Config::approved_prompts`).
  - The fifth row is the triage prompt, and it is not Carbon's: it is sent to `CLARITY_BRAIN_TRIAGE_MODEL`, which the user set to gemini-4-hydrogen for T6.3. The user approved it once, by hash, on the same footing; the triage's model call carries the same budget guard as the distiller's.
  - The variable parts, the previous definitions and the redacted submissions, are data.
  - Each run is capped by `CLARITY_BRAIN_MAX_USD_PER_RUN`.
  - Any change to a fixed file needs a fresh approval.
  - Lab CLI runs from a terminal still need per-prompt approval.
  - The user chose the full lab prompt for the brain: no slimmed prompt and no delta output.
- **Never let a lab account roll into paid usage.** A budget alert is set on every project Carbon runs in (T0.1).
- **Anything outward is the user's call:** pushing, creating a remote, making the repository public, publishing the video or APK, submitting, or a spend beyond the brief's budget. Ask first, every time.

---

## Asking the user

Ask, with options and a recommendation, when:
- a task names a decision as the user's;
- evidence contradicts product.md or an earlier decision;
- a budget would be exceeded, or a Carbon prompt needs approval;
- a task is blocked and the way forward is a product choice;
- the lab account is near its end and a live task is not yet done;
- anything outward-facing is next.

Report outcomes plainly: what landed, what failed, and what the orchestrator itself got wrong.

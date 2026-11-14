# Phase 1 review findings

Review pass over P1 (T1.1..T1.7, T1.1a, T1.3b, T1.6). Branch `review-p1`,
base `main` at `84efae7`. Gate green at the end of the pass.

## Fixed here (small commits on this branch)

- **F1 (fixed): `brands.rs` module doc contradicted the list.** The doc
  said `apple` was not listed as an everyday-word mark, but T1.1a added it
  (device mark). Doc now says `apple` is listed and why. Commit on this
  branch.
- **F2 (fixed): duplicate `"monzo"` in `BLOCKED`.** Present twice (original
  payment list and the absorbed corpus list). Removed the duplicate; `find`
  and the brands tests unaffected. Commit on this branch.
- **F3 (fixed): `core/src/lib.rs` module doc understated redaction.** Said
  "strips OTPs, account and phone numbers"; redact also drops links' paths and
  queries, e-mail and UPI ids, masked accounts and spelled-out digits, and
  never removes names or addresses. Doc updated. Commit on this branch.

## Structural findings (not fixed here; owner named)

- **SF1 — product.md REAL row wording is stale (T1.3b decision 3).**
  `product.md` "Verdicts" table says REAL comes from "Personal allowlist
  match, or benign heuristics — nothing else", but T1.3b made the benign
  row ASK when the model never answers; REAL on that row now needs the model
  to have cleared it. `engine.rs` and its doc table already reflect this.
  Owner: orchestrator (user decision), per T1.3b's handoff; wording to read
  "allowlist match, or a message the model cleared".
- **SF2 — `brands.rs` absorbed marks duplicated T1.1's "not flagged" claim.**
  T1.1's notes said `apple` was left out as an everyday word; T1.1a then
  added it. The phase diary note is historical and now inaccurate. No code
  change needed (code is right); the diary entry should not be edited by this
  agent (orchestrator only). Owner: orchestrator when closing T1.1a.
- **SF3 — `is_iso_date` does not validate the optional time part.** Any
  string beginning with `T` after a valid date is accepted, so
  `generated_at` hygiene is weaker than docs/definitions.md implies
  ("optionally followed by an RFC 3339 time"). Owner: T1.1 if strictness is
  wanted; current behaviour is lenient but not a correctness bug.
- **SF4 — testset/README.md label rubric is thin.** T1.5's Done-when asks for
  a written rubric for ASK vs FAKE. The current README has a three-line
  Labels section. Owner: T1.5 (claimed, uncommitted in another worktree —
  not edited here).

## Pending tasks (not in scope for this review; recorded for status)

- **T1.2a** is `claimed:zcode-t1.2a` with uncommitted work in another
  worktree; skipped per instructions. Its Done-when (gate green on T1.5's set,
  benign rate 0, new recall floor recorded, invariant unchanged) could not be
  verified here. Until it lands, the recall floor in `core/tests/signals.rs`
  (`MIN_FAKE_SIGNAL_RECALL = 0.97`) is still measured on the 34-case English
  FAKE set, not T1.5's.
- **T1.5** is `claimed:claude-opus-t1.5`. The repository's English test cases
  are 60 (34 FAKE / 16 REAL / 10 ASK), not the required 250, and the
  held-out slice (`en-h-` prefix) is empty. `core/tests/testset.rs` and
  `core/tests/corpus.rs` (no-duplicate check) pass on the current set. The
  Done-when could not be verified here.

## Exit criteria status

- T1.1 to T1.7 done: **not yet** — T1.2a and T1.5 are claimed, not closed.
  T1.1, T1.1a, T1.2, T1.3, T1.3b, T1.4, T1.6, T1.7 are done.
- Corpus and test set share no case: **passes** (`core/tests/corpus.rs`,
  `no_line_duplicates_a_test_case`).
- Contracts freeze: **code and docs agree** on the shapes verified
  (`Definitions`, `Family`, `Verdict`, `Signals`, `Assessment`, `Hit`,
  routing table, test-set `Case` format and its serialization names). No
  contract change was made by this review.
- Invariant tests exhaustive and pass; none weakened: **passes**
  (`invariant` 5 tests + engine finalize sweep).

## Gate

`./tools/check.sh` passes at the tip of this branch (fmt, clippy, tests,
secret scan). No `#[allow]`, `#[ignore]`, skipped test or weakened assertion
was introduced.
# P8: Ship

Everything the submission checklist in the hackathon brief requires, kept working until judging ends.

Read first: the hackathon brief's "Submission checklist" and "Judging"; [`../product.md`](../product.md).

---

### T8.1: README and submission text ★
```yaml
requires:   [T5.4, T6.3]
fixture-ok: yes
size:       M · frontier
owns:       README.md, docs/
status:     not-started
```
The value proposition; **exactly where hybrid inference happens** (signature scan in Rust, residue to Nano 4 on device, cloud fallback, Carbon in the lab only), stated so an automated judge finds it; run instructions; the summary of what was built during the event and the disclosure of pre-existing code; the accuracy claim, citing T3.2's held-out numbers only.

**Done when:** a cold reader can build and run from the README; every checklist item about the repository is met.

---

### T8.2: Release APK
```yaml
requires:   [T5.6]
fixture-ok: no
size:       S · mid
owns:       tools/release.sh
status:     claimed:sonnet-t8.2@flash
```
A signed release APK (keystore from the keyring, never committed) and the App Check debug token arrangement for judges, valid until judging ends.

**Done when:** the APK installs on a clean phone and gets verdicts; signing material appears in no file.

**From review-p5.** The Firebase client API key is in the release `BuildConfig`, which is normal for a client key: restrict it in the console to the package and the release signing certificate (the user does this). Play Integrity cannot be tested off Google Play, so prove App Check with the release build here.

---

### T8.3: Demo video ★
```yaml
requires:   [T8.1, T8.2]
fixture-ok: no
size:       M · user
owns:       none
status:     not-started
```
At most three minutes, English, public on YouTube, showing the app on Android: the on-device path on **Gemini Nano 4** (the rules name it; T5.3d's setup, with the probe's model name on screen or in the description) and the cloud-fallback path explicitly, the three verdicts, and the learning loop. Synthetic messages only; no real logos, numbers or names on screen.

**Done when:** the video is public and its link is in the submission text.

---

### T8.4: Public repository
```yaml
requires:   [T8.1, T8.6]
fixture-ok: yes
size:       S · user
owns:       none
status:     not-started
```
History scanned for secrets, the repository made public with Apache-2.0 shown in GitHub's About section. The user's action.

**Done when:** the licence shows in About; a history scan finds no secret.

---

### T8.5: Submission
```yaml
requires:   [T8.3, T8.4]
fixture-ok: no
size:       S · user
owns:       none
status:     not-started
```
The Devpost submission, platform Android. The user's action.

**Done when:** submitted, and the repository, video, APK and debug token are confirmed working through the end of judging.

---

### T8.6: Licence
```yaml
requires:   []
fixture-ok: yes
size:       XS · light
owns:       LICENSE, Cargo.toml, core/Cargo.toml, lab/Cargo.toml, ffi/Cargo.toml, brain/Cargo.toml
status:     in-review
```
No licence until now, by the user's decision. The rules require an open-source licence file detected and shown in the repository's About section; Apache-2.0 is preferred. Add the Apache-2.0 `LICENSE` text and `license = "Apache-2.0"` to the workspace package and each crate.

**Done when:** `LICENSE` holds the unmodified Apache-2.0 text; every crate's manifest names it; the gate passes.

**Notes (T8.6).** `LICENSE` is the canonical Apache-2.0 text fetched from `https://www.apache.org/licenses/LICENSE-2.0.txt` and copied byte-for-byte (`cmp` clean): 11,358 bytes, sha256 `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30`, md5 `3b83ef96387f14655fc854ddc3c6bd57`, LF line endings, appendix intact. The root `Cargo.toml` gains `license = "Apache-2.0"` in `[workspace.package]`; `core`, `lab`, `ffi` and `brain` inherit it with `license.workspace = true`. `cargo metadata --no-deps` reports Apache-2.0 for all four crates; `Cargo.lock` did not change. The gate passes. T8.4's About-section display and the public switch remain the user's.

---

### T8.7: Judge-visit telemetry
```yaml
requires:   [T5.1, T8.2]
fixture-ok: no
size:       S · mid
owns:       android/app/src/main/java/**/telemetry/, tools/visits.sh, docs/telemetry.md
status:     not-started
```
**User request:** a way to see whether judges actually looked. Separate from the engine and the brain. Counts only, no personal data and no device identifiers:
- **App opens of the judges' build:** a per-day open counter written to Firestore through App Check (or Firebase Analytics with identifiers and ad collection off), from the release build only, so test runs don't count.
- **APK downloads:** the release asset's download count (GitHub releases API).
- **Repository traffic:** views and clones (GitHub traffic API). GitHub keeps only 14 days, so `tools/visits.sh` snapshots them into a local file on each run.
- **Video views:** read from YouTube Studio by the user.

`docs/telemetry.md` says what is counted and what is not; the README's privacy note matches it.

**Done when:** opening the release build increments the counter and a debug build does not; `tools/visits.sh` prints downloads and traffic and keeps a snapshot; nothing collected identifies a person or device.

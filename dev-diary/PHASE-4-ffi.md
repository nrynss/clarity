# P4: FFI

Kotlin bindings for clarity-core, and the Android `arm64-v8a` shared library built with the NDK.

Read first: `research/firebase.md` (T0.4, the uniffi and NDK notes); `core/src/lib.rs`.

---

### T4.1: uniffi bindings and the Android library ★
```yaml
requires:   [T1.1, T1.2, T1.3, T1.4]
fixture-ok: yes
size:       M · mid
owns:       ffi/, tools/build-android-lib.sh
status:     done
```
A `clarity-ffi` crate exposing, through uniffi: load definitions from JSON, load the allowlist, `assess`, prompt assembly and verdict validation (once T3.1 lands; until then the T1 surface), `finalize`, `redact`. No logic in the FFI layer beyond type conversion. A script builds the `arm64-v8a` `.so` and the Kotlin sources into a place T5.1 consumes.

**Done when:** the gate builds the crate; a Kotlin (or JVM) smoke test calls `assess` and `finalize` through the bindings and gets the same verdicts as the Rust tests on a handful of test-set cases; the `.so` builds from a clean clone with the documented NDK version.

**Notes (T4.1, in review).** Surface exposed (Kotlin package `app.clarity.ffi`, set in `ffi/uniffi.toml`): `CompiledDefinitions.load(path)` and `.fromJson(json)` (the string form is the Remote Config payload — the one judgment call past the literal task text, flagged for the review), `Allowlist.fromJson(json)`, `assess(defs?, allowlist, text, sender?)` returning an `Assessment` handle with `floor()/stage()/reason()/hits()/signals()/allowlisted()/finalize(model?)`, and `redact(text)`. `Verdict`, `Stage`, `Reason`, `Severity`, `SenderKey` mirror as uniffi enums and `Signals`, `Hit` as records under the contract's names; no logic beyond conversion, and `finalize` delegates to the core's, so the invariant is unbypassable from Kotlin. Versions: `uniffi = "=0.32.2"` (feature `cli`), bindgen run as a bin target of the crate itself (`ffi/src/bin/uniffi-bindgen.rs`, the same two lines as uniffi's own) so generator and library cannot drift; cargo-ndk 4.1.2 (a cargo subcommand in 4.x — the bare `cargo-ndk` binary refuses to run); NDK r30 `30.0.16248370`; JNA 5.17.0 (>= 5.12.0) pinned by sha256 in the smoke script. Outputs: generated Kotlin committed at `ffi/kotlin/app/clarity/ffi/clarity_ffi.kt`; `tools/build-android-lib.sh` lays the arm64 `.so` plus the Kotlin at `ffi/dist/android/jniLibs/arm64-v8a/` and `ffi/dist/android/kotlin/` for T5.1 (gitignored build output, one `.gitignore` line, coordinator-granted). Verified live under the toolchain go: the JVM smoke test (`ffi/smoke/run-smoke.sh`, `JAVA_HOME` from the environment; plain Java, a transcription of the generated JNA layer, so a JDK suffices — no Kotlin compiler) passed all checks: contract version, the twelve API checksums, and the six test-set cases (en-015/en-016 FAKE settled and unrescuable by a REAL model answer, en-045/en-047 ASK with the invariant holding against REAL, en-001 REAL settled on the header key, en-012 benign ASK-then-REAL), plus redaction idempotence; and `tools/build-android-lib.sh` built `libclarity_ffi.so` — `file(1)`: `ELF 64-bit LSB shared object, ARM aarch64, for Android 21, built by NDK r30 (16248370)` — with every `PT_LOAD` at 16384 bytes verified by the NDK's llvm-readelf (the check parses both of its output formats and fails if it parses no segments at all). Rust-side: `ffi/tests/surface.rs` (10 tests) pins the same verdicts in the gate. Two brief-granted exceptions used: the `"ffi"` members line in the root `Cargo.toml`, and the `Cargo.lock` changes exactly as cargo generated them (additions only). Handoffs: T4.2 extends `assess` with T3.1's prompt assembly; T5.1 takes the `ffi/dist/android/` layout, the JNA `@aar` and the ProGuard keep rules listed in `ffi/README.md`; `uniffi::Error` derives require hand-written `Debug`/`Display`; a future schema 2 bump regenerates nothing here (the FFI mirrors types, not the JSON).

---

### T4.2: Bindings follow the verdict contract
```yaml
requires:   [T4.1, T3.1]
fixture-ok: yes
size:       S · light
owns:       ffi/
status:     in-review
```
Add T3.1's prompt assembly and verdict validation to the bindings.

**Done when:** the smoke test covers a model answer finalizing through the bindings.

**Notes (T4.2, in review).** The T3.1 verdict surface is exposed as pure conversion (package `app.clarity.ffi`): `assemble_prompt(defs?, assessment, text, path)` returns `Prompt` (text, lang, path, token estimates, truncation flag), or `ClarityPromptError.OverBudget`; `parse_model_verdict(raw, defs?, lang)` returns `ModelVerdict`, or `ModelAnswerError.Rejected` carrying a `Rejection` kind and no answer text; `finalize_model_verdict(assessment, raw?, defs?, lang)` returns `Finalized {verdict, answer?, rejection?}`, always through the invariant; `verdict_json_schema()` returns `model_verdict::JSON_SCHEMA`. Enums `InferencePath` (`ON_DEVICE`, `CLOUD`), `Lang`, `Rejection`. T4.1's functions are unchanged. The contract version stays 30, since it is uniffi's constant. **T5.3 calls:** `assemble_prompt` with `CLOUD` for any `PREFER_*` mode and `ON_DEVICE` only for `ONLY_ON_DEVICE`; `finalize_model_verdict` with `raw = null` on a failed or refused call and on `OverBudget`; `verdict_json_schema()` as the cloud structured-output schema. `budget::OUTPUT_TOKENS` (the `maxOutputTokens` to set) is not exposed yet; T5.3 needs it. Also fixed: the error fields `message` on `ClarityFfiError.Io` and `.Json` were renamed `detail`, because they clashed with `Throwable.message` and the committed Kotlin did not compile. `ffi/smoke/run-smoke.sh` now checks that the committed Kotlin matches a fresh generation and compiles it with the pinned kotlinc 2.4.21. The smoke test (Java) checks 16 checksums and the verdict contract: a REAL answer on en-045 finalizes to ASK, a fenced answer is `finalize(None)` with its kind, the cloud prompt is redacted, and the schema matches `docs/verdict.md`.

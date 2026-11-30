# clarity-ffi — Kotlin bindings and the Android library

uniffi 0.32.2 over clarity-core, in library mode (proc-macros, no UDL file).
No logic lives here beyond type conversion: every function delegates to
clarity-core, so the safety invariant stays inside the core and cannot be
bypassed from Kotlin. The surface is the T1 pipeline (T4.1) and T3.1's verdict
contract (T4.2): prompt assembly, answer validation, the answer's JSON Schema.

## The surface

Types (mirroring the names the contract froze, `core/src/*.rs`):

- `Verdict` (`REAL | ASK | FAKE`), `Stage` (`SETTLED | NEEDS_MODEL`),
  `Reason` (`DEFINITION_MATCH | WEAK_DEFINITION_MATCH | RISK_SIGNALS |
  ALLOWLISTED | CAUTION | BENIGN`), `Severity` (`LOW | MEDIUM | HIGH`),
  `SenderKey` (`Phone(key) | Header(key)`) — enums.
- `Signals` (money/otp/credentials/urgency/link/phone_number booleans),
  `Hit` (family, severity, evidence) — records.
- `CompiledDefinitions`, `Allowlist`, `Assessment` — object handles.

Functions (Kotlin package `app.clarity.ffi`):

- `CompiledDefinitions.load(path)` / `CompiledDefinitions.fromJson(json)` —
  validate and compile; the file form reads from disk, the string form is the
  Remote Config payload. Both reject exactly what the lab gate rejects.
- `Allowlist.fromJson(json)` — the personal allowlist.
- `assess(defs?, allowlist, text, sender?)` → `Assessment`; the handle's
  methods: `floor()`, `stage()`, `reason()`, `hits()`, `signals()`,
  `allowlisted()`, and `finalize(model?)` — the final verdict, always through
  the safety invariant.
- `redact(text)` — deterministic on-device redaction; idempotent.

The verdict contract (T4.2, `core/src/prompt.rs`, `core/src/model_verdict.rs`,
`docs/verdict.md`):

- `assemble_prompt(defs?, assessment, text, path)` → `Prompt`: the one prompt
  for a message the engine routed to the model. `path` is `InferencePath`
  (`ON_DEVICE` or `CLOUD`); `CLOUD` redacts the message, so any call that can
  reach the cloud (`PREFER_*`) must pass `CLOUD`. `Prompt` carries `text`,
  `lang`, `path`, `estimatedTokens`, `truncated`, `messageShare`. The only
  failure is `ClarityPromptError.OverBudget`: make no model call and use
  `finalize_model_verdict(…, raw = null, …)`.
- `parse_model_verdict(raw, defs?, lang)` → `ModelVerdict` (`verdict`,
  `family` or `null` for `"none"`, `reason`, `lang`). A rejected answer throws
  `ModelAnswerError.Rejected(rejection)`, with the kind as a `Rejection` enum
  (`TOO_LONG`, `MALFORMED`, `UNKNOWN_FAMILY`, `WRONG_LANG`, `EMPTY_REASON`,
  `REASON_TOO_LONG`, `REASON_NOT_ONE_LINE`, `FAMILY_WITH_REAL`). The text of
  the answer is never carried.
- `finalize_model_verdict(assessment, raw?, defs?, lang)` → `Finalized`
  (`verdict`, `answer?`, `rejection?`). This is the one path to a final
  verdict: a rejected or missing answer is `finalize(None)`, an accepted one
  is `finalize(Some(verdict))`, and the invariant decides in the core. Use
  this, not `parse_model_verdict`, to decide a message.
- `verdict_json_schema()` → `String`: `model_verdict::JSON_SCHEMA`, the same
  object `docs/verdict.md` carries (a test checks it). Pass it as the
  structured-output schema on the cloud path.
- `output_tokens()` → `UInt` (256) and `cloud_output_reserve()` → `UInt`
  (2048): core's `prompt::budget::OUTPUT_TOKENS` and `CLOUD_OUTPUT_RESERVE`,
  the `maxOutputTokens` for the on-device and the cloud path (T5.3; the cloud
  model thinks against its cap, Nano does not).
- `Lang` (`EN | HI | ML`): what the prompt asks the answer's `lang` to be
  (`EN` until P9); pass `Prompt.lang` to `parse_model_verdict` and
  `finalize_model_verdict`.

**Contract version.** `uniffi_contract_version` is uniffi's own constant
(30 for uniffi 0.32.2), not a number this crate bumps; it changes only with
the uniffi pin. What changes the surface, and so the generated checksums, is
any change to an exported function, type or error; regenerating and
committing the Kotlin is the bump. T4.2 changed the surface and kept the
contract version at 30.

## Pinned versions

| Tool | Version |
|---|---|
| `uniffi` (crate + bindgen, feature `cli`) | exactly `0.32.2` (`ffi/Cargo.toml`) |
| cargo-ndk | 4.1.2 |
| Android NDK | r30 LTS, revision `30.0.16248370` |
| JNA (Maven `net.java.dev.jna:jna`, `@aar` on Android) | ≥ 5.12.0; 5.17.0 pinned in the smoke script |
| Kotlin compiler (smoke test only: compiles the committed bindings) | `kotlin-compiler-embeddable` 2.4.21 with its seven jars, pinned by sha256 in `ffi/smoke/run-smoke.sh` |

The bindgen binary is a bin target of this crate (`ffi/src/bin/uniffi-bindgen.rs`)
so the generator is always the exact `uniffi` version in the workspace graph —
the generated code checks API checksums against the library at load, and a
version mismatch fails there.

## Regenerating the Kotlin bindings

From a clean clone, from the repository root (the host build needs no NDK):

```sh
cargo build --release -p clarity-ffi
cargo run --release -p clarity-ffi --bin uniffi-bindgen -- \
    generate --library --language kotlin --no-format \
    --out-dir ffi/kotlin target/release/libclarity_ffi.so   # .dylib on macOS
```

The result (`ffi/kotlin/app/clarity/ffi/clarity_ffi.kt`, package set by
`ffi/uniffi.toml`) is committed: the app builds against the committed file,
not a generator it does not have. `tools/build-android-lib.sh` regenerates it
into a temp dir and fails if the committed file is stale.

## Building the Android library

```sh
tools/build-android-lib.sh
```

Documented inputs (each failure comes with a message naming what to do):

- the NDK: `$ANDROID_NDK_HOME`/`$ANDROID_NDK_ROOT`, else `$ANDROID_HOME/ndk/`
  (or `~/Android/Sdk/ndk/`), preferring revision `30.0.16248370`;
- `cargo ndk` (cargo-ndk 4.1.2 on PATH, installed via
  `cargo install cargo-ndk --version 4.1.2`);
- `rustup target add aarch64-linux-android` (the pinned toolchain).

Output (build output, never committed — `ffi/dist/` is gitignored):

```
ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so
ffi/dist/android/kotlin/app/clarity/ffi/clarity_ffi.kt
```

The app (T5.1, as changed by review-p5) copies neither: its source set reads
`ffi/dist/android/jniLibs` and compiles `ffi/kotlin` in place. It pins the JNA `@aar`, and adds ProGuard
keep rules for `com.sun.jna.**` and `app.clarity.ffi.**`. The script also
verifies every ELF `LOAD` segment is 16 KB-aligned (Android 15+) with the
NDK's `llvm-readelf`. That check's parser has a committed unit test
(`ffi/tests/alignment_parser.rs`): it extracts the script's real parser and
runs it against both of llvm-readelf's output formats, a sub-16384 alignment
and an output with no `PT_LOAD` record at all.

## The JVM smoke test

`ffi/smoke/Smoke.java` is a plain-Java transcription of the generated
bindings' JNA layer (same symbols, same structs, same serialization), so it
needs only a JDK and the JNA jar. It asserts the uniffi contract version and
all 19 API checksums the Kotlin asserts, loads the fixture definitions and the
test-set allowlist, checks `assess`/`finalize`/`redact` on test-set cases
against the same verdicts `ffi/tests/surface.rs` pins, and then checks the
verdict contract through the bindings:

- a valid model answer, REAL on en-045 (a money request), parses and
  finalizes to ASK through the invariant; a known family id is kept, an
  unknown one is rejected;
- a Markdown fence around valid JSON (any tag or none, opened, closed or
  both) is accepted like the bare object; a malformed answer (prose after the
  fence) is no answer: `finalize_model_verdict` gives `finalize(None)` with the
  `MALFORMED` kind;
- the cloud-path prompt is redacted (the link's path and the digits are gone),
  the on-device prompt is the message as received;
- `verdict_json_schema()` equals the schema block in `docs/verdict.md`.

```sh
JAVA_HOME=/path/to/jdk ffi/smoke/run-smoke.sh
```

`JAVA_HOME` must point at a JDK (11+; there is no `java` on PATH on this
machine). The script builds the host `x86-64` `.so` itself and fetches
`jna-5.17.0.jar` from Maven Central the first time (pinned by sha256, into
`ffi/dist/jvm/`). Before the smoke test it checks two things about the
committed Kotlin: that a fresh generation from this library matches
`ffi/kotlin/` byte for byte, and that the committed file compiles under
kotlinc 2.4.21. The compiler is not fetched: the seven pinned jars come from
a Gradle cache (or from the directory named by `CLARITY_KOTLIN_JARS`), are
matched by sha256 and copied into `ffi/dist/kotlinc/`. Compiling caught a
real defect (an error field named `message` clashed with `Throwable.message`,
now `detail`), which the Java transcription alone could not see.

## Tests

`ffi/tests/surface.rs` runs in the gate: the exposed surface round-trips the
fixture definitions and the test-set allowlist, pins verdicts for the six
test-set cases above, the invariant through `finalize`, and redaction
idempotence. It also covers the verdict contract: a REAL answer on en-045
finalizes to ASK, a fenced answer is accepted, text after the fence is
no answer, the cloud prompt is redacted, and the schema matches
`docs/verdict.md`.

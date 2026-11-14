# clarity-ffi — Kotlin bindings and the Android library

uniffi 0.32.2 over clarity-core, in library mode (proc-macros, no UDL file).
No logic lives here beyond type conversion: every function delegates to
clarity-core, so the safety invariant stays inside the core and cannot be
bypassed from Kotlin. The surface is the T1 pipeline; T4.2 adds T3.1's prompt
assembly and verdict validation.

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

## Pinned versions

| Tool | Version |
|---|---|
| `uniffi` (crate + bindgen, feature `cli`) | exactly `0.32.2` (`ffi/Cargo.toml`) |
| cargo-ndk | 4.1.2 |
| Android NDK | r30 LTS, revision `30.0.16248370` |
| JNA (Maven `net.java.dev.jna:jna`, `@aar` on Android) | ≥ 5.12.0; 5.17.0 pinned in the smoke script |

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
    --out-dir ffi/kotlin target/release/libclarity_ffi.so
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

T5.1 copies `jniLibs/arm64-v8a/` into `android/app/src/main/jniLibs/` and the
Kotlin sources into its source set, pins the JNA `@aar`, and adds ProGuard
keep rules for `com.sun.jna.**` and `app.clarity.ffi.**`. The script also
verifies every ELF `LOAD` segment is 16 KB-aligned (Android 15+) with the
NDK's `llvm-readelf`.

## The JVM smoke test

`ffi/smoke/Smoke.java` is a plain-Java transcription of the generated
bindings' JNA layer (same symbols, same structs, same serialization), so it
needs only a JDK and the JNA jar. It asserts the uniffi contract version and
all API checksums the Kotlin asserts, loads the fixture definitions and the
test-set allowlist, and checks `assess`/`finalize`/`redact` on test-set cases
against the same verdicts `ffi/tests/surface.rs` pins.

```sh
JAVA_HOME=/path/to/jdk ffi/smoke/run-smoke.sh
```

`JAVA_HOME` must point at a JDK (11+; there is no `java` on PATH on this
machine). The script builds the host `x86-64` `.so` itself, fetches
`jna-5.17.0.jar` from Maven Central the first time (pinned by sha256, into
`ffi/dist/jvm/`), and runs the test with `jna.library.path` pointing at
`target/release`.

## Tests

`ffi/tests/surface.rs` runs in the gate: the exposed surface round-trips the
fixture definitions and the test-set allowlist, pins verdicts for the six
test-set cases above, the invariant through `finalize`, and redaction
idempotence.

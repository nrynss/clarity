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
status:     claimed:glm@zcode
```
A `clarity-ffi` crate exposing, through uniffi: load definitions from JSON, load the allowlist, `assess`, prompt assembly and verdict validation (once T3.1 lands; until then the T1 surface), `finalize`, `redact`. No logic in the FFI layer beyond type conversion. A script builds the `arm64-v8a` `.so` and the Kotlin sources into a place T5.1 consumes.

**Done when:** the gate builds the crate; a Kotlin (or JVM) smoke test calls `assess` and `finalize` through the bindings and gets the same verdicts as the Rust tests on a handful of test-set cases; the `.so` builds from a clean clone with the documented NDK version.

---

### T4.2: Bindings follow the verdict contract
```yaml
requires:   [T4.1, T3.1]
fixture-ok: yes
size:       S · light
owns:       ffi/
status:     not-started
```
Add T3.1's prompt assembly and verdict validation to the bindings.

**Done when:** the smoke test covers a model answer finalizing through the bindings.

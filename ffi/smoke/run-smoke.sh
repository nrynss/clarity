#!/usr/bin/env bash
# Run the Clarity FFI JVM smoke test (ffi/smoke/Smoke.java) against the
# host-built libclarity_ffi.so.
#
# What it needs, and where it comes from:
#   * JAVA_HOME — a JDK (11 or later; the smoke test is a single-file source
#     program, so `java` must be able to compile it: a full JDK, not a bare
#     JRE). There is no java on this system's PATH; export JAVA_HOME first.
#   * cargo — on PATH, with the repository's pinned toolchain, to build the
#     host cdylib (x86-64; no Android NDK involved).
#   * network access to Maven Central the first time, to fetch the JNA jar
#     (net.java.dev.jna:jna:5.17.0, pinned by sha256; uniffi needs >= 5.12.0).
#     It lands in ffi/dist/jvm/, which is build output and never committed.
#
# Usage: ffi/smoke/run-smoke.sh   (from anywhere; it finds the repo root)

set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
repo_root=$(CDPATH= cd -- "$script_dir/../.." && pwd -P)
cd "$repo_root"

fail() { printf 'run-smoke.sh: %s\n' "$1" >&2; exit 1; }

# --- java --------------------------------------------------------------------

if [ -z "${JAVA_HOME:-}" ]; then
    fail "JAVA_HOME is not set. Export it to a JDK (11+; a bare JRE cannot run a single-file source program), e.g. JAVA_HOME=/path/to/jdk. There is no java on PATH on this machine."
fi
JAVA="$JAVA_HOME/bin/java"
[ -x "$JAVA" ] || fail "JAVA_HOME is set but $JAVA is not executable."

# --- host library -------------------------------------------------------------

cargo build --release -p clarity-ffi ||
    fail "cargo could not build clarity-ffi (is cargo on PATH with the pinned toolchain?)"
SO="target/release/libclarity_ffi.so"
[ -f "$SO" ] || fail "expected $SO to exist after the build"

# --- JNA jar -------------------------------------------------------------------

JNA_VERSION=5.17.0
JNA_SHA256=b3a9408e7c51e08ef0e3bfcc08f443f6ec0f6191ba8cd7c18d53d2b22e5bdbc0
JNA_DIR="ffi/dist/jvm"
JNA_JAR="$JNA_DIR/jna-$JNA_VERSION.jar"
JNA_URL="https://repo1.maven.org/maven2/net/java/dev/jna/jna/$JNA_VERSION/jna-$JNA_VERSION.jar"

mkdir -p "$JNA_DIR"
if [ ! -f "$JNA_JAR" ] || ! printf '%s  %s\n' "$JNA_SHA256" "$JNA_JAR" | sha256sum -c --quiet >/dev/null 2>&1; then
    printf 'fetching %s from Maven Central…\n' "jna-$JNA_VERSION.jar"
    curl -fsSL -o "$JNA_JAR" "$JNA_URL" ||
        fail "could not fetch $JNA_URL (network needed the first time; or place the jar at $JNA_JAR yourself)"
fi
printf '%s  %s\n' "$JNA_SHA256" "$JNA_JAR" | sha256sum -c --quiet ||
    fail "sha256 mismatch on $JNA_JAR; delete it and re-run"

# --- the smoke test --------------------------------------------------------------

printf 'running Smoke.java against %s (jna.library.path=target/release)…\n\n' "$SO"
exec "$JAVA" -cp "$JNA_JAR" -Djna.library.path="$repo_root/target/release" \
    ffi/smoke/Smoke.java "$repo_root"

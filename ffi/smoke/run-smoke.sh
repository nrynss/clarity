#!/usr/bin/env bash
# Run the Clarity FFI JVM smoke test (ffi/smoke/Smoke.java) against the
# host-built libclarity_ffi.so, after two checks on the committed Kotlin.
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
#   * a Kotlin 2.4.21 compiler, to compile the committed bindings
#     (ffi/kotlin/app/clarity/ffi/clarity_ffi.kt) so a defect like a field
#     clashing with Throwable.message fails here, not in the app. No network:
#     the seven jars are taken from a Gradle cache (or from the directory in
#     CLARITY_KOTLIN_JARS), each matched by sha256 below, and copied into
#     ffi/dist/kotlinc/ (build output, never committed).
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
case "$(uname -s)" in
    Darwin) host_ext=dylib ;;
    Linux | *BSD | DragonFly) host_ext=so ;;
    *) fail "unsupported host '$(uname -s)': this script knows Linux, the BSDs and macOS" ;;
esac
SO="target/release/libclarity_ffi.$host_ext"
[ -f "$SO" ] || fail "expected $SO to exist after the build"

# --- sha256 -------------------------------------------------------------------

# sha256sum is GNU; macOS ships shasum instead. Either may be absent on a
# minimal host, so fail clearly rather than treating a missing tool as a pass.
if command -v sha256sum >/dev/null 2>&1; then
    sha_ok() { printf '%s  %s\n' "$1" "$2" | sha256sum -c --quiet >/dev/null 2>&1; }
elif command -v shasum >/dev/null 2>&1; then
    sha_ok() { printf '%s  %s\n' "$1" "$2" | shasum -a 256 -c --quiet >/dev/null 2>&1; }
else
    fail "neither sha256sum nor shasum is available to check the pinned jars"
fi

# --- JNA jar -------------------------------------------------------------------

JNA_VERSION=5.17.0
JNA_SHA256=b3a9408e7c51e08ef0e3bfcc08f443f6ec0f6191ba8cd7c18d53d2b22e5bdbc0
JNA_DIR="ffi/dist/jvm"
JNA_JAR="$JNA_DIR/jna-$JNA_VERSION.jar"
JNA_URL="https://repo1.maven.org/maven2/net/java/dev/jna/jna/$JNA_VERSION/jna-$JNA_VERSION.jar"

mkdir -p "$JNA_DIR"
if [ ! -f "$JNA_JAR" ] || ! sha_ok "$JNA_SHA256" "$JNA_JAR"; then
    printf 'fetching %s from Maven Central…\n' "jna-$JNA_VERSION.jar"
    curl -fsSL -o "$JNA_JAR" "$JNA_URL" ||
        fail "could not fetch $JNA_URL (network needed the first time; or place the jar at $JNA_JAR yourself)"
fi
sha_ok "$JNA_SHA256" "$JNA_JAR" ||
    fail "sha256 mismatch on $JNA_JAR; delete it and re-run"

# --- the committed Kotlin is current -----------------------------------------------

# The same check build-android-lib.sh makes: regenerate from this library and
# require the committed tree to match byte for byte.
BINDGEN_DIR="ffi/dist/bindgen-check"
rm -rf "$BINDGEN_DIR"
mkdir -p "$BINDGEN_DIR"
cargo run --release -p clarity-ffi --bin uniffi-bindgen -- \
    generate --library --language kotlin --no-format \
    --out-dir "$BINDGEN_DIR" "$SO" >/dev/null ||
    fail "uniffi-bindgen failed to regenerate the Kotlin bindings"
diff -ru ffi/kotlin "$BINDGEN_DIR" ||
    fail "ffi/kotlin/ is stale: regenerate (see ffi/README.md) and commit the result"
printf 'committed Kotlin bindings match the regenerated output\n'
rm -rf "$BINDGEN_DIR"

# --- kotlinc: the committed bindings compile ----------------------------------------

KOTLIN_VERSION=2.4.21
KOTLINC_DIR="ffi/dist/kotlinc"
# name sha256, in classpath order. The sha256 pins the jars Gradle downloaded
# from Maven Central; a copy with any other hash is never used.
KOTLIN_JARS=(
    "kotlin-compiler-embeddable-$KOTLIN_VERSION.jar ef19419c765e7ac8404465fa026ca8fc4dbb8a822de0fc79aa53c8dce29f1d02"
    "kotlin-stdlib-$KOTLIN_VERSION.jar bd8250210584cb659847dce9cda660f8e9906e5def7fbebcea93dc6dcb6a88a3"
    "kotlin-script-runtime-$KOTLIN_VERSION.jar a658cf5902a1525a06c264a5e42b437e97a6679ddeef8ca641246f270cf6a013"
    "kotlin-reflect-$KOTLIN_VERSION.jar 7c9e8bda3cafa85b65692065acd22578b2843292b4e4baa8361bdc9175746e88"
    "kotlin-daemon-embeddable-$KOTLIN_VERSION.jar 7b3ef24674e5bcffcadfc4e43202ea314194939ecbcdd90a4770b2f1b04e0d07"
    "kotlinx-coroutines-core-jvm-1.8.0.jar 9860906a1937490bf5f3b06d2f0e10ef451e65b95b269f22daf68a3d1f5065c5"
    "annotations-23.0.0.jar 7b0f19724082cbfcbc66e5abea2b9bc92cf08a1ea11e191933ed43801eb3cd05"
)
KOTLIN_SEARCH="${CLARITY_KOTLIN_JARS:-$HOME/.gradle/caches/modules-2/files-2.1}"

mkdir -p "$KOTLINC_DIR"
kt_cp=""
kt_stdlib=""
kt_annotations=""
for entry in "${KOTLIN_JARS[@]}"; do
    name=${entry% *}
    want=${entry#* }
    dest="$KOTLINC_DIR/$name"
    if ! sha_ok "$want" "$dest"; then
        found=""
        while IFS= read -r candidate; do
            if sha_ok "$want" "$candidate"; then
                found="$candidate"
                break
            fi
        done < <(find "$KOTLIN_SEARCH" -name "$name" -type f 2>/dev/null)
        [ -n "$found" ] ||
            fail "no $name with sha256 $want under $KOTLIN_SEARCH; set CLARITY_KOTLIN_JARS to a directory holding the pinned Kotlin $KOTLIN_VERSION jars"
        cp "$found" "$dest"
    fi
    sha_ok "$want" "$dest" ||
        fail "sha256 mismatch on $dest"
    kt_cp="$kt_cp:$dest"
    case "$name" in
        kotlin-stdlib-*) kt_stdlib="$dest" ;;
        annotations-*) kt_annotations="$dest" ;;
    esac
done
kt_cp=${kt_cp#:}

KT_OUT="$KOTLINC_DIR/out"
rm -rf "$KT_OUT"
"$JAVA" -cp "$kt_cp" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
    -no-reflect -no-stdlib \
    -classpath "$kt_stdlib:$kt_annotations:$JNA_JAR" \
    -d "$KT_OUT" ffi/kotlin/app/clarity/ffi/clarity_ffi.kt ||
    fail "kotlinc could not compile ffi/kotlin/app/clarity/ffi/clarity_ffi.kt"
printf 'committed Kotlin bindings compile under kotlinc %s\n\n' "$KOTLIN_VERSION"

# --- the smoke test --------------------------------------------------------------

printf 'running Smoke.java against %s (jna.library.path=target/release)…\n\n' "$SO"
exec "$JAVA" -cp "$JNA_JAR" -Djna.library.path="$repo_root/target/release" \
    ffi/smoke/Smoke.java "$repo_root"

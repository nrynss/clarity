#!/usr/bin/env bash
# Build the Clarity Android library: the arm64-v8a libclarity_ffi.so via
# cargo-ndk, plus the committed Kotlin bindings, laid out for the app (T5.1):
#
#   ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so
#   ffi/dist/android/kotlin/app/clarity/ffi/clarity_ffi.kt
#
# ffi/dist/ is build output: never committed (see .gitignore).
#
# Toolchain, and where this script looks for it:
#   * Android NDK r30 (revision 30.0.16248370), from, in order:
#       1. $ANDROID_NDK_HOME (or $ANDROID_NDK_ROOT), if set and existing;
#       2. $ANDROID_HOME/ndk/30.0.16248370, else the newest under
#          $ANDROID_HOME/ndk/, else $HOME/Android/Sdk/ndk/ the same way
#          (the SDK manager's standard path).
#     A different revision under the standard paths is used with a warning;
#     r30 is the documented one (dev-diary/research/firebase.md, section 8).
#   * cargo-ndk 4.1.2 (`cargo install cargo-ndk --version 4.1.2`), on PATH or
#     at $CARGO_NDK_BIN.
#   * rustup target aarch64-linux-android (`rustup target add
#     aarch64-linux-android`) with the repository's pinned toolchain.
#   * cargo on PATH, for the host build that regenerates the bindings check.
#
# Host: Linux or macOS. The bindings check names the host cdylib by uname -s
# (dylib on macOS, so on Linux and the BSDs) and any other host fails at once
# with a clear unsupported-host message, before any toolchain is looked for.
#
# 16 KB pages: NDK r28+ aligns ELF segments by default; the link flag
# -Wl,-z,max-page-size=16384 is passed anyway, and every LOAD segment is
# verified with the NDK's llvm-readelf when that tool exists.

set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd -P)
cd "$repo_root"

fail() { printf 'build-android-lib.sh: %s\n' "$1" >&2; exit 1; }
note() { printf '    %s\n' "$1"; }

PREFERRED_NDK_REVISION=30.0.16248370   # NDK r30 LTS
TARGET=aarch64-linux-android
ABI=arm64-v8a
DIST=ffi/dist/android

# --- host cdylib name --------------------------------------------------------

# The bindings check runs uniffi-bindgen against the host build of the crate.
# cargo names a cdylib by host: libclarity_ffi.dylib on macOS, libclarity_ffi.so
# on Linux and the BSDs. Pick the name here, before anything is built, and say
# plainly that a host this script cannot name is unsupported rather than
# pointing uniffi-bindgen at a path that cannot exist.
host_os=$(uname -s)
case "$host_os" in
    Darwin) host_ext=dylib ;;
    Linux | FreeBSD | NetBSD | OpenBSD | DragonFly) host_ext=so ;;
    *) fail "unsupported host '$host_os': this script builds the Android library and checks its bindings against the host cdylib, which it knows how to name only on Linux and macOS. Run it on one of those." ;;
esac
host_cdylib="target/release/libclarity_ffi.$host_ext"

# --- locate the NDK -------------------------------------------------------------

ndk_from_dir() {
    # newest revision under <sdk>/ndk/, preferring the documented one
    local d best
    for d in "$1"/ndk/*/; do
        [ -d "$d" ] || continue
        if [ "$(basename "$d")" = "$PREFERRED_NDK_REVISION" ]; then
            best="$d"
            break
        fi
        if [ -z "${best:-}" ] || [ "$(basename "$d")" \> "$(basename "$best")" ]; then
            best="$d"
        fi
    done
    printf '%s' "${best:-}"
}

ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
NDK_DIR=""
NDK_WARN_DIFFERENT=0
if [ -n "$ANDROID_NDK_HOME" ] && [ -d "$ANDROID_NDK_HOME" ]; then
    NDK_DIR="$ANDROID_NDK_HOME"
elif [ -n "$ANDROID_NDK_HOME" ]; then
    fail "ANDROID_NDK_HOME ($ANDROID_NDK_HOME) does not exist. Point it at an NDK r30 install, or unset it to search \$ANDROID_HOME/ndk and \$HOME/Android/Sdk/ndk."
else
    sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
    NDK_DIR=$(ndk_from_dir "$sdk")
    [ -n "$NDK_DIR" ] ||
        fail "no Android NDK found. Install NDK r30 ($PREFERRED_NDK_REVISION) through the SDK manager, or export ANDROID_NDK_HOME=/path/to/ndk. Searched: \$ANDROID_HOME/ndk, \$HOME/Android/Sdk/ndk."
    if [ "$(basename "$NDK_DIR")" != "$PREFERRED_NDK_REVISION" ]; then
        NDK_WARN_DIFFERENT=1
    fi
fi
[ -d "$NDK_DIR/toolchains/llvm/prebuilt" ] ||
    fail "$NDK_DIR does not look like an NDK (no toolchains/llvm/prebuilt)."
NDK_DIR=$(CDPATH= cd -- "$NDK_DIR" && pwd -P)
note "NDK: $NDK_DIR"
[ "$NDK_WARN_DIFFERENT" = 0 ] ||
    note "warning: revision $(basename "$NDK_DIR") is not the documented $PREFERRED_NDK_REVISION (NDK r30); building anyway."
export ANDROID_NDK_HOME="$NDK_DIR"

# --- locate cargo-ndk -------------------------------------------------------------

# cargo-ndk 4.x is a cargo subcommand: it must be invoked as `cargo ndk` (the
# bare `cargo-ndk` binary refuses to run). cargo finds it on PATH or in
# $CARGO_HOME/bin.
if ! cargo ndk --version >/dev/null 2>&1; then
    fail "cargo-ndk not found for cargo. Install the pinned version: cargo install cargo-ndk --version 4.1.2 (its bin dir, usually ~/.cargo/bin, must be on PATH)"
fi
note "cargo-ndk: $(cargo ndk --version | head -1)"

# --- rustup target -----------------------------------------------------------------

if ! bash -c 'rustup target list --installed' 2>/dev/null | grep -q "^$TARGET\$"; then
    fail "rustup target $TARGET is not installed. Run: rustup target add $TARGET"
fi
note "rust target: $TARGET"

# --- the committed Kotlin bindings must match this source -----------------------------

# The .so and the bindings must come from the same build of the same crate
# (the generated code checks a contract checksum at load). Regenerate from the
# host build and compare with what is committed.
note "checking the committed Kotlin bindings are current"
cargo build --release -p clarity-ffi ||
    fail "host build of clarity-ffi failed (the bindings check needs it)"
[ -f "$host_cdylib" ] ||
    fail "the host build did not produce $host_cdylib on $host_os; cannot regenerate the bindings (the host cases at the top of this script are wrong)"
tmp_bindgen=$(mktemp -d)
trap 'rm -rf "$tmp_bindgen"' EXIT
cargo run --release -p clarity-ffi --bin uniffi-bindgen -- \
    generate --library --language kotlin --no-format \
    --out-dir "$tmp_bindgen" "$host_cdylib" >/dev/null ||
    fail "uniffi-bindgen failed to regenerate the Kotlin bindings"
if ! diff -ru ffi/kotlin "$tmp_bindgen"; then
    fail "ffi/kotlin/ is stale: it differs from what this source generates. Regenerate (see ffi/README.md) and commit the result."
fi

# --- build the arm64-v8a .so ----------------------------------------------------------

note "building libclarity_ffi.so for $ABI"
# 16 KB page alignment for Android 15+; explicit even though NDK r28+ defaults to it.
RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" \
    cargo ndk -t "$ABI" -o "$tmp_bindgen/jniLibs" build --release -p clarity-ffi ||
    fail "cargo ndk build failed"

SO="$tmp_bindgen/jniLibs/$ABI/libclarity_ffi.so"
[ -f "$SO" ] || fail "expected $SO from the cargo-ndk build"

# --- verify 16 KB alignment when the NDK's readelf exists ------------------------------

readelf=$(find "$NDK_DIR/toolchains/llvm/prebuilt" -name 'llvm-readelf*' 2>/dev/null | head -1)
if [ -n "$readelf" ]; then
    # Android 15+ (64-bit) needs every PT_LOAD aligned at 16384 (0x4000) or
    # higher. llvm-readelf prints either a one-line table (align is the last
    # field of the LOAD row, e.g. 0x4000) or a multi-line record ("Type:
    # PT_LOAD" … "Alignment: 16384") depending on the tool version; parse
    # both. Zero PT_LOAD records parsed is itself a failure: never pass by
    # parsing nothing.
    align_output=$("$readelf" -lW "$SO" | awk '
        function dec(s) {
            if (s ~ /^0x/) {
                sub(/^0x/, "", s)
                v = 0
                n = split(tolower(s), cs, "")
                for (i = 1; i <= n; i++) {
                    d = index("0123456789abcdef", cs[i]) - 1
                    v = v * 16 + d
                }
                return v
            }
            return s + 0
        }
        $1 == "LOAD" {
            loads++
            if (dec($NF) < 16384) {
                printf "PT_LOAD alignment %s below 16384\n", $NF
                bad = 1
            }
            next
        }
        /Type: PT_LOAD/ { inload = 1; next }
        inload && /Alignment:/ {
            loads++
            if (dec($2) < 16384) {
                printf "PT_LOAD alignment %s below 16384\n", $2
                bad = 1
            }
            inload = 0
        }
        END {
            if (loads == 0) { print "no PT_LOAD segments parsed"; bad = 1 }
            exit bad ? 1 : 0
        }') ||
        fail "$SO failed the 16 KB page-alignment check: $align_output"
    note "16 KB page alignment verified with the NDK's llvm-readelf"
else
    note "warning: llvm-readelf not found under the NDK; 16 KB alignment not verified"
fi

# --- lay it all out for T5.1 ------------------------------------------------------------

mkdir -p "$DIST/jniLibs/$ABI" "$DIST/kotlin"
cp "$SO" "$DIST/jniLibs/$ABI/libclarity_ffi.so"
rm -rf "$DIST/kotlin/app"
cp -r ffi/kotlin/app "$DIST/kotlin/app"

printf '\nbuilt the Android library for T5.1:\n'
find "$DIST" -type f | sort
note "the app reads jniLibs/$ABI/ from $DIST and compiles ffi/kotlin in place (android/app/build.gradle.kts); nothing is copied into android/. It pins net.java.dev.jna:jna:@aar (>= 5.12.0; 5.17.0 current), see ffi/README.md and dev-diary/research/firebase.md section 8."

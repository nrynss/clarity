#!/usr/bin/env bash
# Clarity's gate: the one command that says a change is good.
#
# Runs from any worktree or clone, from any directory, with no network and no
# absolute paths of its own: the repository root is resolved from this script's
# location. CI runs this script and nothing else (see .github/workflows/ci.yml),
# so what passes here is what lands.
#
# Steps, in order; the first failure stops the gate with a message:
#   1. cargo fmt --check
#   2. cargo clippy --workspace --all-targets -- -D warnings
#   3. cargo test --workspace
#   4. the deploy dry run (brain/deploy/check.sh; offline, no gcloud, under a
#      second; a broken deploy plan fails the gate here)
#   5. the Android debug build and unit tests (skipped, with a line saying why,
#      when the JDK, the SDK or the core library is not there; see android_section)
#   6. secret scan over the working tree (tracked or not)
#
# The secret scan prints file names and a category only. It never prints the
# contents or any value found in a file. It walks the working tree rather than
# git's index on purpose: a gitignored file that is present is still a leak.

set -uo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd -P) || exit 1
cd "$repo_root" || exit 1

step() { printf '\n==> %s\n' "$1"; }
fail() {
    printf '\nGATE FAILED: %s\n' "$1" >&2
    exit 1
}
note() { printf '    %s\n' "$1"; }

# --- secret scan -------------------------------------------------------------

# Content markers. Each is assembled from two fragments so that this script
# does not match its own scan: the gate runs on the repository that contains it.
tok_adc_user='authorized_'"user"
tok_adc_refresh='refresh_'"token"
tok_firebase='mobilesdk_app_'"id"
tok_appcheck='appCheckDebug'"Token"
tok_appcheck_env='FIREBASE_APPCHECK_'"DEBUG_TOKEN"
tok_pem='PRIVATE '"KEY-----"

# Name-based categories. Case-insensitive on the basename.
name_reason() {
    case "$1" in
        *application_default_credentials*) printf 'ADC file' ;;
        google-services.json | googleservice-info.plist) printf 'Firebase client config' ;;
        *.keystore | *.jks | *.p12) printf 'keystore' ;;
        *appcheck*debug* | *debug-token*) printf 'App Check debug token' ;;
        *) printf '' ;;
    esac
}

has() { grep -I -F -q -m1 -- "$1" "$2"; }

# Content-based categories, for the file that was renamed to look harmless.
# grep -q keeps the match, and any value in it, off stdout; only the file name
# is ever printed.
content_reason() {
    local file=$1
    if has "$tok_adc_user" "$file" && has "$tok_adc_refresh" "$file"; then
        printf 'ADC file'
    elif has "$tok_pem" "$file"; then
        printf 'private key material'
    elif has "$tok_firebase" "$file"; then
        printf 'Firebase client config'
    elif has "$tok_appcheck" "$file" || has "$tok_appcheck_env" "$file"; then
        printf 'App Check debug token'
    else
        printf ''
    fi
}

scan_secrets() {
    local path base reason found=0

    # Prune VCS metadata and build output. lab/out/ is scratch, not build
    # output, so it is scanned like any other directory.
    while IFS= read -r -d '' path; do
        base=${path##*/}
        reason=$(name_reason "${base,,}")
        if [ -z "$reason" ]; then
            reason=$(content_reason "$path")
        fi
        if [ -n "$reason" ]; then
            printf 'secret scan: %s (%s)\n' "${path#./}" "$reason"
            found=1
        fi
    done < <(find . \
        \( -name .git -o -name target -o -name node_modules -o -name .gradle \
        -o -name build -o -name .idea -o -name __pycache__ \) -prune -o \
        -type f -print0)

    return "$found"
}

# --- android -----------------------------------------------------------------

# Builds the debug app and runs its unit tests (android/, T5.1). It needs a JDK 21
# and the Android SDK, which a fresh clone may not have, and it must never make the
# gate fail for a missing toolchain: every missing prerequisite prints one
# "android: skipped (...)" line and the section passes. Set CLARITY_ANDROID=required
# (CI on a machine that has the SDK) to turn each skip into a failure, or
# CLARITY_ANDROID=skip to skip on purpose.
#
# Where things are looked for, first match wins:
#   JDK 21   $JAVA_HOME, then $HOME/.local/opt/jdk-temurin-21
#   SDK      $ANDROID_HOME, $ANDROID_SDK_ROOT, then $HOME/Android/Sdk (needs platforms/android-36)
#   core .so ffi/dist/android/jniLibs/arm64-v8a/ ; built with tools/build-android-lib.sh when
#            absent or older than its sources (core/, ffi/, the
#            workspace Cargo files). Absent with no cargo-ndk or NDK skips; stale with
#            none of them fails
#   Gradle   android/gradlew, the pinned wrapper. It runs with --offline first, so a warm
#            Gradle cache (the wrapper distribution and the dependencies in
#            ~/.gradle) needs no network. If that fails because something is not
#            cached, it retries online when the network is reachable and skips when it is
#            not; any other failure is a real failure.
android_skip() {
    if [ "${CLARITY_ANDROID:-}" = required ]; then
        fail "android: required but unavailable ($1)"
    fi
    note "android: skipped ($1)"
}

android_section() {
    local jdk="" sdk="" d out rc major so why
    so=ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so

    if [ "${CLARITY_ANDROID:-}" = skip ]; then
        note "android: skipped (CLARITY_ANDROID=skip)"
        return 0
    fi

    for d in "${JAVA_HOME:-}" "$HOME/.local/opt/jdk-temurin-21"; do
        if [ -n "$d" ] && [ -x "$d/bin/java" ]; then
            jdk=$d
            break
        fi
    done
    [ -n "$jdk" ] || { android_skip "no JDK 21 found: set JAVA_HOME"; return 0; }
    major=$("$jdk/bin/java" -version 2>&1 | sed -n '1s/.*version "\([0-9]*\).*/\1/p')
    if [ -z "$major" ] || [ "$major" -lt 21 ]; then
        android_skip "the JDK found is older than 21: set JAVA_HOME"
        return 0
    fi

    for d in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "$HOME/Android/Sdk"; do
        if [ -n "$d" ] && [ -d "$d/platforms/android-36" ] && [ -d "$d/build-tools" ]; then
            sdk=$d
            break
        fi
    done
    [ -n "$sdk" ] || { android_skip "no SDK: set ANDROID_HOME to an SDK with platforms/android-36"; return 0; }

    # The .so is build output, so it can be older than the sources it came from. It
    # is rebuilt when it is absent or when any file it is built from (core/, ffi/ apart
    # from ffi/dist/, the workspace Cargo files and the pinned toolchain) is newer
    # than it. Modification time is the test because it needs no stamp file that
    # could itself go stale, and a checkout that changes a source bumps that file's
    # time, so switching branches also counts as a change. An absent .so with no
    # NDK or cargo-ndk skips (a fresh clone); a stale one with no NDK or cargo-ndk
    # fails, because passing on an out-of-date library would hide a broken build.
    why=""
    if [ ! -f "$so" ]; then
        why="absent"
    elif [ -n "$(find core ffi Cargo.toml Cargo.lock rust-toolchain.toml \
        -path ffi/dist -prune -o -type f -newer "$so" -print -quit)" ]; then
        why="stale"
    fi
    if [ -n "$why" ]; then
        if command -v cargo >/dev/null 2>&1 && cargo ndk --version >/dev/null 2>&1 &&
            { [ -d "${ANDROID_NDK_HOME:-}" ] || ls -d "$sdk"/ndk/*/ >/dev/null 2>&1; }; then
            note "rebuilding the core library for arm64 ($why; tools/build-android-lib.sh)"
            ANDROID_HOME=$sdk tools/build-android-lib.sh ||
                fail "tools/build-android-lib.sh failed; the Android build needs its output"
        elif [ "$why" = stale ]; then
            fail "android: $so is older than its sources and cannot be rebuilt (cargo-ndk or the NDK is missing); install them or run tools/build-android-lib.sh"
        else
            android_skip "no core library: ffi/dist/android is absent and cargo-ndk or the NDK is missing"
            return 0
        fi
    fi

    export JAVA_HOME=$jdk ANDROID_HOME=$sdk
    out=$(mktemp)
    note "gradle: assembleDebug and testDebugUnitTest (offline first)"
    (cd android && ./gradlew --console=plain --offline :app:assembleDebug :app:testDebugUnitTest) >"$out" 2>&1
    rc=$?
    if [ "$rc" -ne 0 ] && grep -q -E 'offline mode|No cached version|No cached resource' "$out"; then
        if command -v curl >/dev/null 2>&1 && curl -sfI --max-time 8 https://dl.google.com >/dev/null 2>&1; then
            note "gradle: cache not warm; retrying online"
            (cd android && ./gradlew --console=plain :app:assembleDebug :app:testDebugUnitTest) >"$out" 2>&1
            rc=$?
        else
            rm -f "$out"
            android_skip "Gradle cache not warm and no network"
            return 0
        fi
    fi
    if [ "$rc" -ne 0 ]; then
        tail -n 60 "$out"
        rm -f "$out"
        fail "the Android debug build or its unit tests failed (output above; run android/gradlew by hand for more)"
    fi
    tail -n 3 "$out"
    rm -f "$out"
    note "android: debug build and unit tests passed"
}

# --- deploy dry run -----------------------------------------------------------

# Validates deploy.sh's dry run offline (brain/deploy/check.sh): every step
# plans, gcloud is never called, the project id is in no line, every setting is
# checked and no service-account address or region is hard-coded. It stages
# everything in a temp dir and reads no credential or network, so it is quick
# and runs from any worktree or a fresh clone by the relative path from the
# repository root. A broken deploy plan fails the gate here.
deploy_section() {
    brain/deploy/check.sh || fail "the deploy dry run is broken (brain/deploy/check.sh); see its output above"
}

# --- gate --------------------------------------------------------------------

printf 'Clarity gate in %s\n' "$repo_root"

step "cargo fmt --check"
cargo fmt --check || fail "formatting differs; run 'cargo fmt' and re-run the gate"

step "cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings ||
    fail "clippy reported warnings; fix them rather than allowing them"

step "cargo test --workspace"
cargo test --workspace || fail "'cargo test --workspace' failed"

step "deploy dry run (brain/deploy/check.sh)"
deploy_section

step "android debug build and unit tests"
android_section

step "secret scan"
scan_secrets ||
    fail "secret material found in the working tree; the files are named above, remove them or move them to the keyring (see AGENTS.md)"

note "no credential material found"

printf '\nGATE PASSED\n'

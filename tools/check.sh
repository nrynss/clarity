#!/usr/bin/env bash
# Clarity's gate: the one command that says a change is good.
#
# Runs from any worktree or clone, from any directory, with no network and no
# absolute paths of its own: the repository root is resolved from this script's
# location. CI runs this script and nothing else (see .github/workflows/ci.yml),
# so what passes here is what lands.
#
# Steps, in order; the first failure stops the gate with a message:
#   0. the gate's own self-checks (scan_selftest, scripts_selftest): a planted
#      keystore must be caught, only real build output may be pruned, and the
#      build scripts may use no host-specific construct that breaks off Linux
#   1. cargo fmt --check
#   2. cargo clippy --workspace --all-targets -- -D warnings
#   3. cargo test --workspace
#   4. the generator's tests (tools/generate/test_generate.py; skipped, with a
#      line saying why, when python3 is absent)
#   5. the shell suites (tools/test_env.sh and tools/test_visits.sh; each skips
#      itself when its optional tool is absent)
#   6. the deploy dry run (brain/deploy/check.sh; offline, no gcloud, under a
#      second; a broken deploy plan fails the gate here)
#   7. the Android debug build and unit tests (skipped, with a line saying why,
#      when the JDK, the SDK or the core library is not there; see android_section)
#   8. secret scan over the working tree (tracked or not)
#
# The secret scan prints file names and a category only. It never prints the
# contents or any value found in a file. It walks the working tree rather than
# git's index on purpose: a gitignored file that is present is still a leak.
# Only genuine build output (gitignored dependency trees and compile output) is
# pruned, by path, never a directory that merely happens to be named build/.

set -uo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P) || exit 1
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

# Name-based categories. Case-insensitive on the basename; the caller lower-cases
# with tr because the shell's own case conversion is bash 4 only and this gate
# must work under the bash 3.2 macOS ships.
name_reason() {
    case "$1" in
        *application_default_credentials*) printf 'ADC file' ;;
        google-services.json | googleservice-info.plist) printf 'Firebase client config' ;;
        *.keystore | *.jks | *.p12) printf 'keystore' ;;
        *appcheck*debug* | *debug-token*) printf 'App Check debug token' ;;
        *) printf '' ;;
    esac
}

# marker <marker> <file>: 0 present, 1 absent (grep -I also skips binary
# files), 2 grep could not read the file. A read error is never "clean": the
# caller fails the gate, so a broken scan can never report a clean tree.
marker() {
    local rc
    grep -I -F -q -m1 -- "$1" "$2" 2>/dev/null
    rc=$?
    case "$rc" in
        0 | 1) return "$rc" ;;
        *)
            printf 'secret scan: cannot read %s\n' "$2" >&2
            return 2
            ;;
    esac
}

# Content-based categories, for the file that was renamed to look harmless.
# grep -q keeps the match, and any value in it, off stdout; only the file name
# is ever printed.
content_reason() {
    local file=$1 rc
    marker "$tok_adc_user" "$file"
    rc=$?
    [ "$rc" -le 1 ] || return 2
    if [ "$rc" -eq 0 ]; then
        marker "$tok_adc_refresh" "$file"
        rc=$?
        [ "$rc" -le 1 ] || return 2
        if [ "$rc" -eq 0 ]; then
            printf 'ADC file'
            return 0
        fi
    fi
    marker "$tok_pem" "$file"
    rc=$?
    [ "$rc" -le 1 ] || return 2
    if [ "$rc" -eq 0 ]; then
        printf 'private key material'
        return 0
    fi
    marker "$tok_firebase" "$file"
    rc=$?
    [ "$rc" -le 1 ] || return 2
    if [ "$rc" -eq 0 ]; then
        printf 'Firebase client config'
        return 0
    fi
    marker "$tok_appcheck" "$file"
    rc=$?
    [ "$rc" -le 1 ] || return 2
    if [ "$rc" -eq 0 ]; then
        printf 'App Check debug token'
        return 0
    fi
    marker "$tok_appcheck_env" "$file"
    rc=$?
    [ "$rc" -le 1 ] || return 2
    if [ "$rc" -eq 0 ]; then
        printf 'App Check debug token'
        return 0
    fi
    printf ''
}

# scan_secrets [root]: 0 when clean, 1 when a file was reported, 2 when the scan
# itself failed. The caller must treat 2 as a failure, never as clean.
scan_secrets() {
    local root=${1:-.} path base base_lc reason rc found=0 list

    # Only genuine build output is pruned, and by path: a directory elsewhere
    # that merely has one of those names is source, is scanned like any other
    # and can be committed. Everything pruned here is gitignored, so nothing git
    # could commit is skipped. .claude/worktrees/ holds task checkouts of this
    # repository (gitignored); each is a separate tree that runs this gate on
    # itself, and walking their target directories from the main checkout would
    # read gigabytes pointlessly.
    #
    # The prune matches directories only (-type d): a regular *file* named
    # target, build, node_modules or __pycache__ is source that git can commit,
    # so it is scanned. In a worktree .git is a file (the gitlink), and it is
    # scanned too rather than skipped.
    list=$(mktemp "${TMPDIR:-/tmp}/clarity-scan.XXXXXX") || {
        printf 'secret scan: cannot create a temp file\n' >&2
        return 2
    }
    if ! find "$root" \
        \( -type d \
        \( -path "$root/.git" \
        -o -path "$root/target" \
        -o -path "$root/node_modules" \
        -o -path "$root/site/node_modules" \
        -o -path "$root/.claude/worktrees" \
        -o -path "$root/android/.gradle" \
        -o -path "$root/android/.kotlin" \
        -o -path "$root/android/build" \
        -o -path "$root/android/*/build" \
        -o -name __pycache__ \) -prune \) \
        -o -type f -print0 >"$list"; then
        rm -f "$list"
        printf 'secret scan: find failed under %s\n' "$root" >&2
        return 2
    fi

    while IFS= read -r -d '' path; do
        base=${path##*/}
        base_lc=$(printf '%s' "$base" | LC_ALL=C tr '[:upper:]' '[:lower:]')
        rc=$?
        if [ "$rc" -ne 0 ] || [ -z "$base_lc" ]; then
            rm -f "$list"
            printf 'secret scan: cannot lower-case the name of %s\n' "$path" >&2
            return 2
        fi
        reason=$(name_reason "$base_lc")
        rc=$?
        if [ "$rc" -ne 0 ]; then
            rm -f "$list"
            printf 'secret scan: name check failed for %s\n' "$path" >&2
            return 2
        fi
        if [ -z "$reason" ]; then
            reason=$(content_reason "$path")
            rc=$?
            if [ "$rc" -ne 0 ]; then
                rm -f "$list"
                return 2
            fi
        fi
        if [ -n "$reason" ]; then
            printf 'secret scan: %s (%s)\n' "${path#./}" "$reason"
            found=1
        fi
    done <"$list"
    rm -f "$list"

    return "$found"
}

# Proves the scan on every run, on the shell running the gate: a keystore and a
# renamed private key are caught, a directory merely named build/ is scanned,
# and only genuine build output is pruned. The temp tree holds invented markers
# and is removed whatever the outcome.
scan_selftest() {
    local tmp out rc want dir

    tmp=$(mktemp -d "${TMPDIR:-/tmp}/clarity-scan-test.XXXXXX") ||
        fail "gate self-check: cannot create a temp tree"
    if ! mkdir -p "$tmp/tools/build" "$tmp/tools/node_modules" "$tmp/lab/runs/target" \
        "$tmp/target" "$tmp/site/node_modules" "$tmp/android/app/build" \
        "$tmp/tools/generate/__pycache__"; then
        rm -rf "$tmp"
        fail "gate self-check: cannot lay out the temp tree"
    fi
    : >"$tmp/release.jks"                             # keystore, by name
    : >"$tmp/GoogleService-Info.plist"                # Firebase config, by name
    printf '%s\n' "$tok_pem" >"$tmp/renamed.txt"      # private key, by content
    : >"$tmp/tools/build/planted.jks"                 # not a build output
    : >"$tmp/tools/node_modules/planted.jks"          # not a dependency tree
    : >"$tmp/lab/runs/target/planted.jks"             # not a cargo target
    : >"$tmp/target/ignored.jks"                      # cargo output
    : >"$tmp/site/node_modules/ignored.jks"           # dependency tree
    : >"$tmp/android/app/build/ignored.jks"           # Gradle output
    : >"$tmp/tools/generate/__pycache__/ignored.jks"  # Python bytecode

    out=$(scan_secrets "$tmp")
    rc=$?
    if [ "$rc" -ne 1 ]; then
        rm -rf "$tmp"
        fail "gate self-check: the secret scan did not report a planted keystore (status $rc)"
    fi
    for want in \
        "release.jks (keystore)" \
        "GoogleService-Info.plist (Firebase client config)" \
        "renamed.txt (private key material)" \
        "tools/build/planted.jks (keystore)" \
        "tools/node_modules/planted.jks (keystore)" \
        "lab/runs/target/planted.jks (keystore)"; do
        case "$out" in
            *"$want"*) ;;
            *)
                rm -rf "$tmp"
                fail "gate self-check: the secret scan missed '$want'"
                ;;
        esac
    done
    for want in "target/ignored.jks" "site/node_modules/ignored.jks" \
        "android/app/build/ignored.jks" "__pycache__/ignored.jks"; do
        case "$out" in
            *"$want"*)
                rm -rf "$tmp"
                fail "gate self-check: the secret scan did not prune build output '$want'"
                ;;
        esac
    done
    rm -rf "$tmp"

    tmp=$(mktemp -d "${TMPDIR:-/tmp}/clarity-scan-test.XXXXXX") ||
        fail "gate self-check: cannot create a second temp tree"
    out=$(scan_secrets "$tmp")
    rc=$?
    rm -rf "$tmp"
    if [ "$rc" -ne 0 ] || [ -n "$out" ]; then
        fail "gate self-check: the secret scan reported something in an empty tree (status $rc)"
    fi

    # A regular file named like a pruned build *directory* is source that git
    # can commit, so the prune must match directories only and every one of
    # these files must be scanned and reported.
    tmp=$(mktemp -d "${TMPDIR:-/tmp}/clarity-scan-test.XXXXXX") ||
        fail "gate self-check: cannot create a third temp tree"
    if ! mkdir -p "$tmp/files/android/app" "$tmp/files/site" "$tmp/files/.claude"; then
        rm -rf "$tmp"
        fail "gate self-check: cannot lay out the file-name tree"
    fi
    for dir in .git target node_modules site/node_modules __pycache__ \
        android/build android/app/build android/.gradle android/.kotlin \
        .claude/worktrees; do
        printf '%s\n' "$tok_pem" >"$tmp/files/$dir" || {
            rm -rf "$tmp"
            fail "gate self-check: cannot plant a regular file named $dir"
        }
    done
    out=$(scan_secrets "$tmp/files")
    rc=$?
    rm -rf "$tmp"
    if [ "$rc" -ne 1 ]; then
        fail "gate self-check: a secret in a file named like build output was not reported (status $rc)"
    fi
    for dir in .git target node_modules site/node_modules __pycache__ \
        android/build android/app/build android/.gradle android/.kotlin \
        .claude/worktrees; do
        case "$out" in
            *"/$dir (private key material)"*) ;;
            *) fail "gate self-check: the secret scan skipped a regular file named $dir" ;;
        esac
    done

    note "secret scan: self-check passed (planted files caught, build output pruned)"
}

# --- gate self-checks ---------------------------------------------------------

# Negative controls for the host assumptions fixed in issues #8 and #15: each
# fails the gate if the construct comes back.
scripts_selftest() {
    local bash4_case gnu_stat
    # A bash-4-only case conversion is a bad substitution under bash 3.2; inside
    # a command substitution it leaves the reason empty and the scan passes.
    bash4_case='\$\{[A-Za-z_][A-Za-z0-9_]*(\[[^]]*\])?(,,|\^\^)'
    if grep -n -E "$bash4_case" "$script_dir/check.sh"; then
        fail "gate self-check: check.sh uses a bash-4-only case conversion; bash 3.2 would fail open"
    fi
    # GNU stat's size flag is rejected by BSD stat, inside a command
    # substitution, where set -e does not stop the script. The boundary is
    # spelled with POSIX classes: \b is a GNU extension that BSD grep does not
    # honour, so a guard built on it would be inert on the macOS host it is for.
    gnu_stat='(^|[^[:alnum:]_])[s]tat[[:space:]]+-c([^[:alnum:]_]|$)'
    if grep -n -E "$gnu_stat" "$script_dir"/build-*.sh; then
        fail "gate self-check: a build script uses the GNU-only size form of stat"
    fi
    # cargo names the host cdylib by host (dylib on macOS); the Android bindings
    # step must pick it, not guess Linux's.
    if grep -n -F 'target/release/libclarity_ffi.so' "$script_dir/build-android-lib.sh"; then
        fail "gate self-check: build-android-lib.sh hard-codes the Linux host cdylib name"
    fi
    note "gate self-checks: portable shell constructs only"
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

# --- generator tests ----------------------------------------------------------

# tools/generate/test_generate.py holds the Python mirror of the brand rules in
# core/src/brands.rs and the generator's text helpers (issues #21). It uses only
# the standard library and no network. A missing python3 skips with a line
# saying so, the way a missing Android toolchain does; a failing test always
# fails the gate.
generator_section() {
    if ! command -v python3 >/dev/null 2>&1; then
        note "generator tests: skipped (no python3)"
        return 0
    fi
    python3 -I "$repo_root/tools/generate/test_generate.py" ||
        fail "the generator's tests failed (tools/generate/test_generate.py)"
}

# tools/test_env.sh and tools/test_visits.sh cover env.sh's account switch and
# visits.sh's per-day snapshot and token handling (issues #12 and #16). Both are
# offline; each skips itself when its optional tool is absent, and a failing
# check always fails the gate.
shell_suites_section() {
    bash "$repo_root/tools/test_env.sh" ||
        fail "the env.sh tests failed (tools/test_env.sh)"
    bash "$repo_root/tools/test_visits.sh" ||
        fail "the visits.sh tests failed (tools/test_visits.sh)"
}

# --- gate --------------------------------------------------------------------

main() {
    local rc

    printf 'Clarity gate in %s\n' "$repo_root"

    step "gate self-checks"
    scan_selftest
    scripts_selftest

    step "cargo fmt --check"
    cargo fmt --check || fail "formatting differs; run 'cargo fmt' and re-run the gate"

    step "cargo clippy --workspace --all-targets -- -D warnings"
    cargo clippy --workspace --all-targets -- -D warnings ||
        fail "clippy reported warnings; fix them rather than allowing them"

    step "cargo test --workspace"
    cargo test --workspace || fail "'cargo test --workspace' failed"

    step "generator tests (tools/generate/test_generate.py)"
    generator_section

    step "shell suites (tools/test_env.sh, tools/test_visits.sh)"
    shell_suites_section

    step "deploy dry run (brain/deploy/check.sh)"
    deploy_section

    step "android debug build and unit tests"
    android_section

    step "secret scan"
    scan_secrets
    rc=$?
    case "$rc" in
        0) note "no credential material found" ;;
        1) fail "secret material found in the working tree; the files are named above, remove them or move them to the keyring (see AGENTS.md)" ;;
        *) fail "the secret scan could not complete; the working tree is not known to be clean" ;;
    esac

    printf '\nGATE PASSED\n'
}

# Sourced by a test to exercise one function; executed as the gate.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    main "$@"
fi

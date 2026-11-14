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
#   4. secret scan over the working tree (tracked or not)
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

# --- gate --------------------------------------------------------------------

printf 'Clarity gate in %s\n' "$repo_root"

step "cargo fmt --check"
cargo fmt --check || fail "formatting differs; run 'cargo fmt' and re-run the gate"

step "cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings ||
    fail "clippy reported warnings; fix them rather than allowing them"

step "cargo test --workspace"
cargo test --workspace || fail "'cargo test --workspace' failed"

step "secret scan"
scan_secrets ||
    fail "secret material found in the working tree; the files are named above, remove them or move them to the keyring (see AGENTS.md)"

note "no credential material found"

printf '\nGATE PASSED\n'

#!/usr/bin/env bash
# Clarity release APK: build the Android app, align it, sign it with the release
# key from the keyring, verify the signature and print what the user has to do
# in the Firebase console (T8.2).
#
# Usage:
#   tools/release.sh            build, sign, verify and print the console steps
#   tools/release.sh --help     this text
#
# It works from any worktree or directory: the repository root is resolved from
# this script's location (the way tools/check.sh does). It is not part of the
# gate; tools/check.sh still builds the debug app and scans the tree.
#
# What it does, in order:
#   1. Finds a JDK 21 ($JAVA_HOME, else ~/.local/opt/jdk-temurin-21) and an
#      Android SDK with platforms/android-36 ($ANDROID_HOME, $ANDROID_SDK_ROOT,
#      else ~/Android/Sdk), and the newest build-tools that hold apksigner,
#      zipalign and aapt2. Reading the keyring entry (step 4) needs jq or
#      python3. A missing prerequisite is a failure, never a skip. The
#      Firebase client config is optional ($CLARITY_FIREBASE_CONFIG, else
#      ~/.config/clarity/google-services.json): without it the script warns
#      and builds an APK that has no cloud path and no Remote Config.
#   2. Builds ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so with
#      tools/build-android-lib.sh when it is absent or older than the core/ffi
#      sources (cargo-ndk 4.1.2, NDK r30 and the aarch64-linux-android target
#      are needed; see ffi/README.md).
#   3. Runs android/gradlew :app:assembleRelease, --offline first (a warm Gradle
#      cache needs no network) with one online retry when the cache is cold.
#   4. Reads the signing key from the keyring entry
#        service android-keystore account clarity
#      whose value is a JSON object:
#        {"format":"pkcs12","alias":"clarity",
#         "base64":"<base64 of the .p12>",
#         "password":"<store and key password>"}
#      The decoded keystore goes to a private mktemp -d directory outside the
#      tree (under $TMPDIR, else /tmp; umask 077, mode 600) that a trap removes
#      on every exit it can catch, which a kill -9 is not. The password reaches
#      apksigner through the environment (--ks-pass env:... and --key-pass
#      env:...), never a command line. Nothing is copied into the tree and no
#      value is printed. The script refuses to run under a shell trace (set -x,
#      bash -x), which would print the entry and the password, and refuses a
#      TMPDIR inside the repository. The password variables exist only around
#      the apksigner call; zipalign and Gradle never see them.
#   5. zipaligns the unsigned APK, signs it with apksigner (alias clarity) and
#      verifies it with apksigner verify --verbose --print-certs. The signed
#      APK is build output (gitignored), never a source file:
#        android/app/build/outputs/apk/release/clarity-release.apk
#   6. Prints the APK's path, size, package, version, minSdk/targetSdk and its
#      certificate SHA-1 and SHA-256, then the Firebase client API-key
#      restriction command (the user's console action; this script calls no
#      gcloud and changes nothing) and an honest App Check note.
#
# The Firebase client API key is in the release BuildConfig, which is normal
# for a client key. It must be restricted in the console to this package and
# this signing certificate. The command is printed with <KEY_RESOURCE_NAME> as
# a placeholder; the project is taken from $CLARITY_GCP_PROJECT (source
# tools/env.sh) and is never printed or hard-coded here.
#
# App Check: the release APK uses Play Integrity and contains no debug App
# Check provider and no debug secret. On-device verdicts make no cloud call
# and need no App Check. A sideloaded APK cannot get the PLAY_RECOGNIZED
# verdict by default, so the cloud path needs that requirement relaxed in the
# project's App Check settings for the judging window. That is a console
# change in the project the APK is built for. For this entry it was made for
# the judging window (a sideloaded release build got a cloud answer); for a
# build of your own it is yours to make.

set -euo pipefail

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P) || exit 1
repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd -P) || exit 1
cd "$repo_root" || exit 1

step() { printf '\n==> %s\n' "$1"; }
note() { printf '    %s\n' "$1"; }
fail() {
    printf '\nRELEASE FAILED: %s\n' "$1" >&2
    exit 1
}

usage() {
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"
}

# A trace would print the keyring entry and the password, so refuse one before
# anything else runs: bash -x, set -x, set -o xtrace and SHELLOPTS=xtrace all
# set the x flag.
case $- in
    *x*) fail "refusing to run under a shell trace (set -x, bash -x): it would print the signing key and its password" ;;
esac

case "${1:-}" in
    -h | --help) usage; exit 0 ;;
    "") ;;
    *) fail "unknown argument '$1' (see --help)" ;;
esac

PACKAGE=app.clarity.android
SO=ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so
RELEASE_DIR=android/app/build/outputs/apk/release
SIGNED_APK=$RELEASE_DIR/clarity-release.apk

# --- a private scratch directory, removed on every exit ---------------------

umask 077
# The decoded keystore must never land in the tree: refuse a TMPDIR that is the
# repository or inside it (symlinks resolved).
tmp_base=${TMPDIR:-/tmp}
tmp_real=$(CDPATH= cd -- "$tmp_base" 2>/dev/null && pwd -P) ||
    fail "TMPDIR is not a directory: the decoded keystore needs a private temporary directory outside the tree"
case "$tmp_real/" in
    "$repo_root"/*) fail "TMPDIR is inside the repository: the decoded keystore would land in the tree; point TMPDIR outside it" ;;
esac
work_dir=$(mktemp -d "$tmp_real/clarity-release.XXXXXX") ||
    fail "could not create a temporary directory outside the tree"
cleanup() {
    rm -rf -- "$work_dir"
    unset CLARITY_KEYSTORE_PASS CLARITY_KEY_PASS
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

# --- JDK 21, Android SDK and build-tools ------------------------------------

step "locating the JDK, the SDK and the build-tools"

jdk=""
for d in "${JAVA_HOME:-}" "${HOME:-}/.local/opt/jdk-temurin-21"; do
    if [ -n "$d" ] && [ -x "$d/bin/java" ]; then
        jdk=$d
        break
    fi
done
[ -n "$jdk" ] ||
    fail "no JDK 21 found: set JAVA_HOME to a JDK 21, or install it at ~/.local/opt/jdk-temurin-21"
jdk_major=$("$jdk/bin/java" -version 2>&1 | sed -n '1s/.*version "\([0-9]*\).*/\1/p')
if [ -z "$jdk_major" ] || [ "$jdk_major" -lt 21 ]; then
    fail "the JDK at $jdk is older than 21: point JAVA_HOME at a JDK 21"
fi
note "JDK: $jdk (version $jdk_major)"

sdk=""
for d in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "${HOME:-}/Android/Sdk"; do
    if [ -n "$d" ] && [ -d "$d/platforms/android-36" ] && [ -d "$d/build-tools" ]; then
        sdk=$d
        break
    fi
done
[ -n "$sdk" ] ||
    fail "no Android SDK with platforms/android-36 and build-tools found: set ANDROID_HOME (or ANDROID_SDK_ROOT) to the SDK"
note "SDK: $sdk"

build_tools=""
while IFS= read -r d; do
    if [ -x "$d/apksigner" ] && [ -x "$d/zipalign" ] && [ -x "$d/aapt2" ]; then
        build_tools=$d
        break
    fi
done < <(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d -print | sort -Vr)
[ -n "$build_tools" ] ||
    fail "no build-tools with apksigner, zipalign and aapt2 under $sdk/build-tools"
note "build-tools: ${build_tools##*/}"

# The Gradle wrapper and apksigner both need java on PATH; JAVA_HOME is what
# Gradle reads.
export JAVA_HOME=$jdk ANDROID_HOME=$sdk
PATH="$jdk/bin:$PATH"
export PATH

# A release APK built without the Firebase client config starts and can still
# answer on device, but has no cloud path and no Remote Config. Say so; do not
# fail, because the on-device path does not need Firebase.
firebase_config=${CLARITY_FIREBASE_CONFIG:-${HOME:-}/.config/clarity/google-services.json}
if [ ! -f "$firebase_config" ]; then
    note "warning: no Firebase client config at the configured path"
    note "         the APK will have empty Firebase values: no cloud fallback and no Remote Config"
fi

# --- the arm64 core library -------------------------------------------------

step "checking the arm64 core library"

why=""
if [ ! -f "$SO" ]; then
    why=absent
elif [ -n "$(find core ffi Cargo.toml Cargo.lock rust-toolchain.toml \
    -path ffi/dist -prune -o -type f -newer "$SO" -print -quit)" ]; then
    why=stale
fi
if [ -n "$why" ]; then
    note "$SO is $why; building it with tools/build-android-lib.sh"
    ANDROID_HOME=$sdk tools/build-android-lib.sh ||
        fail "tools/build-android-lib.sh failed; the release APK needs $SO (cargo-ndk 4.1.2, NDK r30 and the aarch64-linux-android target; see ffi/README.md)"
fi
[ -f "$SO" ] ||
    fail "$SO is still missing after the build; run tools/build-android-lib.sh by hand"

# --- the unsigned release build ---------------------------------------------

step "building the release APK (offline first)"

[ -x android/gradlew ] || fail "android/gradlew is missing or not executable"
gradle_log=$work_dir/gradle.log
rc=0
(cd android && ./gradlew --console=plain --offline :app:assembleRelease) >"$gradle_log" 2>&1 || rc=$?
if [ "$rc" -ne 0 ] && grep -q -E 'offline mode|No cached version|No cached resource' "$gradle_log"; then
    if ! command -v curl >/dev/null 2>&1; then
        tail -n 40 "$gradle_log" >&2 || true
        fail "the Gradle cache is not warm and curl is missing, so the network could not be checked (install curl, or run android/gradlew :app:assembleRelease online once)"
    elif curl -sfI --max-time 8 https://dl.google.com >/dev/null 2>&1; then
        note "the Gradle cache is cold; retrying online once"
        rc=0
        (cd android && ./gradlew --console=plain :app:assembleRelease) >"$gradle_log" 2>&1 || rc=$?
    else
        tail -n 40 "$gradle_log" >&2 || true
        fail "the Gradle cache is not warm and there is no network to fetch it (run android/gradlew :app:assembleRelease online once)"
    fi
fi
if [ "$rc" -ne 0 ]; then
    tail -n 60 "$gradle_log" >&2 || true
    fail "android/gradlew :app:assembleRelease failed (output above; run it by hand in android/ for more)"
fi
note "Gradle: assembleRelease passed"

[ -d "$RELEASE_DIR" ] || fail "Gradle produced no $RELEASE_DIR"
input=""
for candidate in app-release-unsigned.apk app-release.apk; do
    if [ -f "$RELEASE_DIR/$candidate" ]; then
        input=$RELEASE_DIR/$candidate
        break
    fi
done
if [ -z "$input" ]; then
    input=$(find "$RELEASE_DIR" -maxdepth 1 -type f -name '*.apk' \
        ! -name 'clarity-release*.apk' -print | sort | sed -n '$p')
fi
[ -n "$input" ] || fail "no release APK found under $RELEASE_DIR after the build"
note "unsigned input: $input"

# --- the signing key, from the keyring to a private temporary directory -----

step "reading the signing key from the keyring"

command -v secret-tool >/dev/null 2>&1 ||
    fail "secret-tool not found; the signing key lives in the keyring (service android-keystore account clarity)"
# The parser must exist before the entry is read, so a missing tool never
# leaves the secret in a variable for nothing.
command -v jq >/dev/null 2>&1 || command -v python3 >/dev/null 2>&1 ||
    fail "neither jq nor python3 is available to read the keyring entry"
keystore_json=$(secret-tool lookup service android-keystore account clarity 2>/dev/null) || keystore_json=
[ -n "$keystore_json" ] ||
    fail "no signing key in the keyring: store the JSON entry as 'service android-keystore account clarity' (its shape is in --help)"
json_field() {
    if command -v jq >/dev/null 2>&1; then
        printf '%s' "$keystore_json" | jq -r --arg field "$1" '.[$field] // empty' 2>/dev/null || true
    else
        printf '%s' "$keystore_json" |
            python3 -c 'import json, sys; value = json.load(sys.stdin).get(sys.argv[1]); print("" if value is None else value)' "$1" 2>/dev/null || true
    fi
}

keystore_format=$(json_field format)
keystore_alias=$(json_field alias)
keystore_b64=$(json_field base64)
keystore_password=$(json_field password)
unset keystore_json
[ "$keystore_format" = pkcs12 ] ||
    fail "the keyring entry is not format pkcs12 (see --help for its shape)"
[ "$keystore_alias" = clarity ] ||
    fail "the keyring entry's alias is not clarity; this script signs with --ks-key-alias clarity"
[ -n "$keystore_b64" ] || fail "the keyring entry has no base64 field"
[ -n "$keystore_password" ] || fail "the keyring entry has no password field"

keystore=$work_dir/clarity.p12
if ! printf '%s' "$keystore_b64" | base64 -d >"$keystore" 2>/dev/null; then
    fail "the keyring entry's base64 field does not decode to a keystore"
fi
unset keystore_b64
chmod 600 "$keystore"
[ -s "$keystore" ] || fail "the decoded keystore is empty"

# apksigner reads the passwords from the environment (exported only around the
# signing call below, so zipalign and Gradle never inherit them). They are never
# put on a command line.
note "keystore decoded to a private temporary file (mode 600); it is removed on exit"

# --- align, sign, verify ----------------------------------------------------

step "aligning and signing"

aligned=$work_dir/clarity-release-aligned.apk
rm -f -- "$SIGNED_APK"
"$build_tools/zipalign" -f -p 4 "$input" "$aligned" ||
    fail "zipalign failed on $input"

# 16 KB page support (Android 15+): the uncompressed arm64 .so must also sit on
# a 16 KB boundary. If the 4 KB page alignment above left it off one, realign
# from the unsigned input with the page size the platform needs.
if ! "$build_tools/zipalign" -c -P 16 4 "$aligned" >/dev/null 2>&1; then
    note "the .so is not on a 16 KB boundary after -p 4; realigning for 16 KB pages"
    "$build_tools/zipalign" -f -P 16 4 "$input" "$aligned" ||
        fail "zipalign (16 KB page alignment) failed on $input"
    "$build_tools/zipalign" -c -P 16 4 "$aligned" >/dev/null 2>&1 ||
        fail "the aligned APK still fails the 16 KB page-alignment check"
fi

export CLARITY_KEYSTORE_PASS=$keystore_password
export CLARITY_KEY_PASS=$keystore_password
"$build_tools/apksigner" sign \
    --ks "$keystore" \
    --ks-type PKCS12 \
    --ks-key-alias clarity \
    --ks-pass env:CLARITY_KEYSTORE_PASS \
    --key-pass env:CLARITY_KEY_PASS \
    --out "$SIGNED_APK" \
    "$aligned" ||
    fail "apksigner sign failed"
unset CLARITY_KEYSTORE_PASS CLARITY_KEY_PASS keystore_password

rc=0
verify=$("$build_tools/apksigner" verify --verbose --print-certs "$SIGNED_APK" 2>&1) || rc=$?
printf '%s\n' "$verify"
[ "$rc" -eq 0 ] || fail "apksigner verify failed on the signed APK"

"$build_tools/zipalign" -c -P 16 4 "$SIGNED_APK" >/dev/null 2>&1 ||
    fail "the signed APK is not aligned for 16 KB pages"

# --- what was built ---------------------------------------------------------

step "the signed release APK"

badging=$("$build_tools/aapt2" dump badging "$SIGNED_APK") ||
    fail "aapt2 could not read the signed APK"
package_name=$(printf '%s\n' "$badging" | sed -n "s/^package: name='\([^']*\)'.*/\1/p" | sed -n '1p')
version_code=$(printf '%s\n' "$badging" | sed -n "s/.*versionCode='\([^']*\)'.*/\1/p" | sed -n '1p')
version_name=$(printf '%s\n' "$badging" | sed -n "s/.*versionName='\([^']*\)'.*/\1/p" | sed -n '1p')
min_sdk=$(printf '%s\n' "$badging" | sed -n "s/^minSdkVersion:'\([^']*\)'.*/\1/p; s/^sdkVersion:'\([^']*\)'.*/\1/p" | sed -n '1p')
target_sdk=$(printf '%s\n' "$badging" | sed -n "s/^targetSdkVersion:'\([^']*\)'.*/\1/p")
sha1=$(printf '%s\n' "$verify" | sed -n 's/^Signer #1 certificate SHA-1 digest: //p' | sed -n '1p')
sha256=$(printf '%s\n' "$verify" | sed -n 's/^Signer #1 certificate SHA-256 digest: //p' | sed -n '1p')
size_bytes=$(wc -c <"$SIGNED_APK" | tr -d ' ')
[ -n "$package_name" ] && [ -n "$sha1" ] && [ -n "$sha256" ] ||
    fail "could not read the package name or the certificate digests from the signed APK"
# Android API-key restrictions take the SHA-1 colon-separated and upper case;
# apksigner prints it as lower-case hex without separators.
sha1_api=$(printf '%s' "$sha1" | tr -d ':' | tr 'a-f' 'A-F' | sed 's/../&:/g; s/:$//')

note "path:        $SIGNED_APK"
note "size:        $size_bytes bytes"
note "package:     $package_name"
note "version:     $version_name (versionCode $version_code)"
note "SDK:         minSdk $min_sdk, targetSdk $target_sdk"
note "SHA-1:       $sha1"
note "SHA-1 (API-key form): $sha1_api"
note "SHA-256:     $sha256"
note "the APK is Gradle build output (gitignored); no signing material is in the tree"

# --- the user's console actions --------------------------------------------

step "Firebase client API key: restrict it in the console (your action)"

note "The release APK carries the ordinary Firebase client API key in its BuildConfig,"
note "which is normal for a client key. Restrict that key to this package and this"
note "release certificate. This script calls no gcloud and changes nothing."
printf '\n'
if [ -n "${CLARITY_GCP_PROJECT:-}" ]; then
    project_arg='--project "$CLARITY_GCP_PROJECT"'
else
    project_arg='--project <PROJECT_ID>'
fi
printf '    gcloud services api-keys update <KEY_RESOURCE_NAME> \\\n'
printf '      %s \\\n' "$project_arg"
printf '      --allowed-application=sha1_fingerprint=%s,package_name=%s\n' "$sha1_api" "$PACKAGE"
printf '\n'
note "<KEY_RESOURCE_NAME> is the key's resource name, projects/<PROJECT_ID>/locations/global/keys/<KEY_ID>,"
note "from: gcloud services api-keys list --project ..."
note "The project comes from \$CLARITY_GCP_PROJECT (source tools/env.sh) and is never printed here."
printf '\n'
note "Console fallback: Google Cloud console -> APIs & Services -> Credentials ->"
note "the Android API key for $PACKAGE -> Edit -> Application restrictions ->"
note "Android apps -> add package name $PACKAGE and the SHA-1 above -> Save."
note "Leave the key's API restrictions alone (the Firebase AI Logic API must stay"
note "allowed); this is the application restriction that locks the key to the app."

step "App Check for judges (a console step in the project the APK is built for)"

note "This release APK uses Play Integrity. It contains no debug App Check provider"
note "and no debug secret: the debug provider is a debug-only dependency."
note "- On-device verdicts (Gemini Nano) make no cloud call and need no App Check."
note "- The cloud fallback goes through Firebase AI Logic, which requires App Check."
note "  A sideloaded APK is not a Play install, so by default it cannot get the"
note "  PLAY_RECOGNIZED verdict. Judges with a sideloaded build get the cloud fallback"
note "  only if that project's App Check Play Integrity settings have that requirement"
note "  relaxed for the judging window (a console change). For this entry it was"
note "  relaxed; for a build of your own it is yours to make, and until you make it"
note "  the build gets on-device verdicts where Nano is available and no cloud answer"
note "  elsewhere."

printf '\nDone: %s\n' "$SIGNED_APK"

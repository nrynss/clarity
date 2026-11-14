# Clarity Android app

Kotlin, package `app.clarity.android`, Gradle Kotlin DSL with a version catalog
(`gradle/libs.versions.toml`, every version exact). This is the T5.1 scaffold: the core
bridge, Firebase, App Check and Remote Config, with a placeholder screen that runs the
start-up checks. T5.2 to T5.6 build on it.

## What you need

| Thing | Where it is looked for |
|---|---|
| JDK 21 | `$JAVA_HOME`, else `~/.local/opt/jdk-temurin-21` (not on PATH on this machine) |
| Android SDK with `platforms/android-36` and build-tools | `$ANDROID_HOME` / `$ANDROID_SDK_ROOT`, else `~/Android/Sdk` |
| The core library | `ffi/dist/android/jniLibs/arm64-v8a/libclarity_ffi.so`, built by `tools/build-android-lib.sh` (needs cargo-ndk 4.1.2, NDK r30 and the `aarch64-linux-android` target; see `ffi/README.md`) |
| The Firebase client config | outside the repository, see below |
| The App Check debug secret | the keyring, see below |

Gradle itself is the pinned wrapper (`gradlew`, Gradle 9.9.1, distribution sha256 in
`gradle/wrapper/gradle-wrapper.properties`). AGP 9.5.1, Kotlin 2.4.21, Firebase BoM 35.2.0,
`firebase-ai-ondevice` 16.0.0-beta08 (outside the BoM), JNA 5.17.0 as `@aar`.
`minSdk` 26, `targetSdk` and `compileSdk` 36.

## Build and test

```sh
tools/build-android-lib.sh        # once, and after any change to core/ or ffi/
export JAVA_HOME=~/.local/opt/jdk-temurin-21 ANDROID_HOME=~/Android/Sdk
cd android
./gradlew :app:assembleDebug :app:testDebugUnitTest
```

`./tools/check.sh` runs the same two Gradle tasks (see "The gate" below). The APK lands in
`app/build/outputs/apk/debug/`. `:app:assembleRelease` builds too (unsigned; R8 on, with the
keep rules in `app/proguard-rules.pro`).

The app takes its Kotlin bindings from the committed `ffi/kotlin/` and its `.so` from
`ffi/dist/android/`; neither is copied into `android/`. The generated bindings do not compile
as committed (uniffi's error classes declare `val message`, which clashes with
`Throwable.message`), so `prepareFfiKotlin` copies them into `app/build/generated/ffi-kotlin`
with that one identifier renamed. The real fix is a one-word rename in `ffi/src/lib.rs`; once it
lands the rename matches nothing and the copy is verbatim.

## The Firebase client config stays outside the repository

The Firebase client config file (the one the Google services plugin reads) is never copied
into the tree; the gate fails on its name and on its content. `app/build.gradle.kts` reads it at
build time from, first match wins:

1. `-Pclarity.firebaseConfig=/path`
2. `CLARITY_FIREBASE_CONFIG=/path`
3. `~/.config/clarity/google-services.json`

and turns the five values the app needs (API key, application id, project id, project number,
storage bucket) into `BuildConfig` fields. At run time `FirebaseBootstrap` builds
`FirebaseOptions` from them and initialises the default app by hand. The Google services Gradle
plugin is not used. Without the file the fields are empty, the app builds and starts, and says
"no client values in this build" instead of initialising Firebase. The application id is
selected by package name from the file; no project id is written anywhere in this repository.

## App Check

- **Release:** Play Integrity (`firebase-appcheck-playintegrity`). Needs the project linked in
  the Play Console and, by default, a Play-recognised install
  (`dev-diary/research/firebase.md` section 5). Not testable off Google Play.
- **Debug:** the debug provider (`debugImplementation` only, so it is not in a release build).
  The secret registered in the console is in the keyring
  (`service firebase-appcheck-debug account clarity`). It is never in the build: not in
  BuildConfig, resources, `local.properties` or any file in the tree. Hand it to the installed
  debug app from the keyring over adb stdin (nothing on a command line, nothing logged):

```sh
adb install -r app/build/outputs/apk/debug/app-debug.apk
secret-tool lookup service firebase-appcheck-debug account clarity |
  adb exec-in run-as app.clarity.android sh -c 'mkdir -p files && cat > files/dev-secret'
adb shell am force-stop app.clarity.android
adb shell am start -n app.clarity.android/.MainActivity
```

On start the debug build's `DevSecretHandoff` moves `files/dev-secret` into the provider's own
SharedPreferences store and deletes the file. That store is the SDK's persistence layer; its
name and key were read from the 20.1.0 artifact, not from the documentation, so a Firebase
update can move them (the symptom is `FAIL app-check ... 403` in logcat). The handoff is
needed once per install (the store survives app restarts, not an uninstall or clearing the
app's data).

`run-as` works only on debuggable builds, so this cannot be done to a release build.

## Checking it on a device

```sh
adb logcat -s ClarityBoot:V
```

The app writes one line per check, statuses and lengths only, never a token or a key:

```
PASS core-bridge: floor=ASK final=ASK redacted_len=143
PASS firebase-init: default app initialised
PASS app-check: token fetched provider=debug length=...
PASS remote-config: fetch ok activated=... status=-1 definitions_version=0 pack_len=0
```

(`status=-1` is `LAST_FETCH_STATUS_SUCCESS`.) A debug build can also make one AI Logic call,
only when asked: `adb shell am start -n app.clarity.android/.MainActivity --ez ai_probe true`
sends the fixed prompt "Reply OK" to the cloud model once and logs `PASS/FAIL ai-logic`. It
spends a request, so it is never part of normal start-up.

An emulator works: an API 36 `google_apis` x86_64 image reports `arm64-v8a` in
`ro.product.cpu.abilist` (ARM translation), so the arm64-only `.so` loads on it. It has no
AICore, so it stands in for a phone without Gemini Nano (cloud path), not for one with it.

## Remote Config

Two parameters, defaults in `RemoteConfigKeys`: `definitions_pack` (the whole definitions pack
as one JSON string; empty means keep the bundled pack) and `definitions_version` (a number). The
minimum fetch interval is 0 in debug and 12 hours in release. `RemoteConfigGateway.fetch` does
`fetchAndActivate`; T5.6 reads the pack through the core and decides whether to use it.

## The gate

`tools/check.sh` has an Android section (after `cargo test`, before the secret scan). It builds
the debug app and runs the unit tests when a JDK 21 and an SDK with `platforms/android-36` are
found, and otherwise prints `android: skipped (...)` and passes. `CLARITY_ANDROID=required`
turns a skip into a failure (for a CI machine that has the SDK); `CLARITY_ANDROID=skip` skips on
purpose. It runs Gradle `--offline` first, so a warm `~/.gradle` needs no network; a cold cache
with network gets one online retry, and a cold cache without network skips. The skip rules and
the lookup order are in the comment above `android_section`.

## Layout

```
app/src/main    ClarityApp (Firebase + App Check), MainActivity (placeholder), BootChecks,
                CoreBridge, FirebaseBootstrap, RemoteConfigGateway/Keys, AiLogicProbe
app/src/debug   AppAttestation (debug provider) and DevSecretHandoff
app/src/release AppAttestation (Play Integrity)
app/src/test    JVM unit tests
```

# Judge-visit telemetry (T8.7)

A way to see whether judges looked, kept deliberately separate from the engine and
the brain. **Counts only.** Nothing here identifies a person or a device, and nothing here
reads, stores or transmits a message, a sender, a contact, a verdict or a report.

## What is counted, exactly

| Signal | Source | The only value recorded |
|---|---|---|
| App opens of the judges' build | Firebase Analytics (release build only) | one `judge_app_open` event with **zero parameters**, per process start |
| APK downloads | GitHub Releases API, latest release | the integer sum of `download_count` over `.apk` assets |
| Repository traffic | GitHub traffic API | `views.count`, `views.uniques`, `clones.count`, `clones.uniques` (14-day window) |
| Video views | YouTube Studio, read by a person | whatever the Studio page shows; no API and no file in this repository |

The app-open event has **no fields at all**: no user id, no device id, no advertising id, no
session id, no install id, no flag, no string, no number. Its name is the whole payload. The
day grouping used by the local fake counter (`2026-11-17`-style) is a date bucket, not an
identifier, and is not sent as an event parameter. Firebase's own per-day dimension provides
the "per-day open counter" when the events are read back; `tools/visits.sh` stores the GitHub
daily counts in its snapshot the same way.

## What is **not** collected

- No message text, screenshot, OCR text, verdict, family name or explanation.
- No phone number, sender id, e-mail, name, contact or allowlist entry.
- No device identifier: IMEI, Android ID, advertising ID (Ad ID / GAID), SSAI, serial, MAC,
  app-instance id supplied by us.
- No IP address, location, language, network, build-time secret or account value.
- No per-person view of views or clones: GitHub's `uniques` is an aggregate number it reports,
  not a list we can attribute to anyone.
- No YouTube data is fetched or copied into the tree; the user reads the studio page.

The release manifest declares the advertising-id permission
(`com.google.android.gms.permission.AD_ID`), which the Analytics library adds to it; two flags
in the manifest, `google_analytics_adid_collection_enabled` and
`google_analytics_ssaid_collection_enabled`, both `false`, turn that collection off.

The snapshot file holds UTC dates and small integers and nothing else (see below).

## App opens: release only

`app.clarity.android.telemetry.JudgeVisitTelemetry.recordOpen(isRelease, day, counter)` is the
whole decision. It writes one parameterless `OpenEvent` to an `OpenCounter` when `isRelease`
is true, and returns false without touching the counter when it is false. The caller passes
`!BuildConfig.DEBUG`, so a debug build, a test run and an emulator run cannot increment the
judges' number. This is pinned by JVM tests in
`android/app/src/test/java/app/clarity/android/telemetry/` using a fake counter. **No live
Firebase write was made to produce this task's evidence.** The production sink is compiled
into the release path: a small `OpenCounter` calls
`FirebaseAnalytics.logEvent(name, Bundle.EMPTY)` from the one process-wide hook, with the
dependency and the identifier-off manifest flags in place (below). A debug build takes
neither the call nor the event.

## APK downloads and repository traffic: `tools/visits.sh`

Requires `jq`. Configuration is environment-only; no owner, repository, token or path is
hard-coded in the script.

```sh
CLARITY_GITHUB_REPO=owner/name tools/visits.sh
```

Environment:

| Variable | Meaning |
|---|---|
| `CLARITY_GITHUB_REPO` | `owner/name` of the repository; required for a live call |
| `CLARITY_GITHUB_API` | API base, default `https://api.github.com`; override for a local stub |
| `CLARITY_GITHUB_TOKEN` / `GITHUB_TOKEN` | optional token for a private repo; otherwise the keyring entry `service github account clarity`. Sent in an `Authorization` header only, never printed or written to disk |
| `CLARITY_VISITS_SNAPSHOT` | snapshot path, default `$HOME/.local/share/clarity/visits-snapshot.json` (outside the repository) |
| `CLARITY_VISITS_FIXTURES` | directory holding `releases.json`, `views.json`, `clones.json`; when set, the script makes **no network call** and reads those files |

The script prints `apk_downloads` and the 14-day `views` / `views_uniques` and `clones` /
`clones_uniques` totals. It files each day of the window under its own UTC date (`views`,
`views_uniques`, `clones`, `clones_uniques`), with quiet days at zero, and records the window
totals as `views_14d`, `views_14d_uniques`, `clones_14d` and `clones_14d_uniques` on the
run's own day; the snapshot stays sorted by date. A later run overwrites repeated days and
refreshes the window totals instead of duplicating them.
GitHub keeps traffic for only 14 days, so the snapshot is the durable history. It is created
with mode 600 and must never be committed: the default path is outside the tree; if you move
it inside, add that path to `.gitignore` yourself.

It can be demonstrated fully offline either with fixture files (`CLARITY_VISITS_FIXTURES`) or
against a local stub through `CLARITY_GITHUB_API`; both modes were used as evidence for T8.7.
No live GitHub call is needed to run or test it.

## Video views

No API. The user opens YouTube Studio, reads the view count for the public demo video, and
reports it in the submission or the handoff log. Nothing is fetched by this task and nothing
is written into the repository.

## Wiring (implemented) and the README's privacy note

The app-open path is wired into the build. The exact lines now in place are:

1. In `android/gradle/libs.versions.toml`, the BoM-managed Firebase Analytics artifact (no version):
   ```toml
   firebase-analytics = { module = "com.google.firebase:firebase-analytics" }
   ```
2. In `android/app/build.gradle.kts`, in `dependencies { }`, next to the other Firebase lines:
   ```kotlin
   implementation(libs.firebase.analytics)
   ```
3. In `android/app/src/main/AndroidManifest.xml`, inside `<application>`, to turn analytics
   identifiers and ad collection off by default:
   ```xml
   <meta-data android:name="google_analytics_adid_collection_enabled" android:value="false" />
   <meta-data android:name="google_analytics_ssaid_collection_enabled" android:value="false" />
   ```
   `firebase-analytics` is the only new dependency; no Firestore rules change and no new
   collection are needed for this path.
4. In `android/app/src/main/java/app/clarity/android/ClarityApp.kt`, the only process-wide hook
   is `Application.onCreate`. Once `FirebaseBootstrap.init(this)` yields a non-null app, and
   only when `!BuildConfig.DEBUG`, it calls `JudgeVisitTelemetry.recordOpen` with a small
   `OpenCounter` whose `record` calls
   `FirebaseAnalytics.getInstance(this@ClarityApp).logEvent(event.name, Bundle.EMPTY)`. The
   whole block is in a `try/catch` that logs only the exception's class name, so telemetry can
   never abort startup. `day` is a date bucket for the local fake; Analytics derives its own
   date. Both merged manifests (debug and release) carry the two identifier-off flags.

The README's privacy note (T8.1) carries this text word for word, and must keep matching this
document:

> **Privacy.** To see whether people looked at the entry, we count only aggregate opens of
> the release build, APK downloads and repository views/clones. For this counting we do not
> collect your messages, phone numbers, names, contacts, device or advertising identifiers,
> or any information about who you are; we never read your SMS. Video views are read by hand
> in YouTube Studio.

## Limits

- No live Firebase write, GitHub call, YouTube request, phone, token or console change was
  made for this task's evidence. The release-only gate is proved with JVM fakes and the GitHub
  reader with fixture responses and a localhost stub.
- The release-gated call path is compiled into the app and the identifier-off flags appear in
  both merged manifests. The debug build never records regardless. No live Firebase event was
  sent to produce this evidence; the gate proves the code compiles and the JVM fakes prove the
  gate and the event shape.

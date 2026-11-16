# Firebase AI Logic, Nano 4, App Check, Remote Config, uniffi (T0.4)

What the official documentation says about the Android half of Clarity, for
T0.5 (the Firebase project), T1.1 (the prompt budget), T3.1 and T3.2 (the
verdict prompt and schema), T4.1 (bindings and the `.so`), T5.1, T5.3 and T5.6
(the app), and T8.3 (the video). Reading plus two offline experiments; no
Firebase or Google Cloud command was run, no project was created and no model
was called.

Every answer names its source. Pages are recorded by URL and by the version
label they show (artifact versions, BoM version, "Experimental", "beta"),
never by the day they were read. Quotes are a few words at most; the rest is
summary. Where the sources disagree or say nothing, the answer says so and
names the task that must find out on a device.

---

## 1. Hybrid inference on Android

**Mode names.** `InferenceMode.PREFER_ON_DEVICE`, `InferenceMode.ONLY_ON_DEVICE`,
`InferenceMode.PREFER_IN_CLOUD`, `InferenceMode.ONLY_IN_CLOUD`, passed as
`OnDeviceConfig(mode = …)` when the `GenerativeModel` is created. The
underscore spelling in product.md and the hackathon brief (`prefer_on_device`)
is the Web SDK's; Kotlin uses the upper-case companion constants. Behaviour:

| Mode | Uses | Falls back |
|---|---|---|
| `PREFER_ON_DEVICE` | on-device model if it is available and supports the request | to cloud, after logging an error |
| `ONLY_ON_DEVICE` | on-device model | never; throws |
| `PREFER_IN_CLOUD` | cloud if online and the model is available | to on-device **only when offline**; any other cloud failure throws |
| `ONLY_IN_CLOUD` | cloud | never; throws |

A cloud model name is mandatory for every mode except `ONLY_ON_DEVICE`: the SDK
has no default. The on-device model is chosen by category
(`OnDeviceModelOption`): `STABLE` (the default), `PREVIEW` and `PREVIEW_FAST`
(see §3). The configuration is fixed for the life of a `GenerativeModel`
instance; a different mode needs a new instance. On-device generation
parameters go in `onDeviceConfig` (`maxOutputTokens`, `temperature`, `topK`,
`seed`, `candidateCount`, `modelOption`), cloud ones in `generationConfig`;
each applies only to its own path.

Sources:
- https://firebase.google.com/docs/ai-logic/hybrid/android/get-started (labelled Experimental; the on-device Prompt API is "in beta")
- https://firebase.google.com/docs/ai-logic/hybrid/android/configuration-options (labelled Experimental)
- https://developer.android.com/ai/hybrid (same four modes, same semantics)

**Pinned artifacts.** Exactly as the Firebase hybrid pages show them, and
confirmed as the newest release in Google's Maven metadata
(`https://dl.google.com/android/maven2/com/google/firebase/<artifact>/maven-metadata.xml`):

| Artifact | Version | Note |
|---|---|---|
| `com.google.firebase:firebase-bom` | 35.2.0 | newest BoM in the Android release notes |
| `com.google.firebase:firebase-ai` | 18.2.0 | in BoM 35.2.0; on-device needs 17.10.0 or later |
| `com.google.firebase:firebase-ai-ondevice` | 16.0.0-beta08 | **not in the BoM**: pin it explicitly |
| `com.google.firebase:firebase-ai-ksp-processor` | 17.0.0 | `ksp(…)`, needed for structured output on device (§2) |
| `com.google.firebase:firebase-appcheck-playintegrity` | 20.1.0 | in BoM 35.2.0 |
| `com.google.firebase:firebase-appcheck-debug` | 20.1.0 | debug builds only |
| `com.google.firebase:firebase-config` | 24.0.1 | in BoM 35.2.0 |
| `com.google.firebase:firebase-firestore` | 27.2.0 | in BoM 35.2.0 |

`firebase-ai-ondevice` needs `minSdk` 26 (`firebase-ai` alone needs 24). The
KSP and kotlinx-serialization plugin versions are shown only as
`LATEST_VERSION` on the Firebase page; ML Kit's structured-output page asks for
KSP 2.3.6 or later. T5.1 pins both.

Sources: the two pages above;
https://firebase.google.com/docs/ai-logic/hybrid/android/generate-structured-output;
https://firebase.google.com/support/release-notes/android (BoM 35.2.0 table).

**Which path answered.** Every response carries `inferenceSource`, whose value
is `ON_DEVICE` or `IN_CLOUD`; in Kotlin it is read as
`response.inferenceSource` (on a structured response, through its inner
`response`). The page calls it most useful with the two `PREFER_` modes. This is
what T5.3 records and T5.4 shows, and what the video points at. Firebase's AI
monitoring dashboard shows data for cloud calls only, so the app's own record is the only evidence of the device path.

Source: https://firebase.google.com/docs/ai-logic/hybrid/android/configuration-options

**Other limits that touch the product.** On-device inference needs the app in
the **foreground** (a share-sheet activity is). AICore enforces a per-app
quota and returns `BUSY` or `PER_APP_BATTERY_USE_QUOTA_EXCEEDED`; back off.
Requests never trigger the model download: the app checks
`FirebaseAIOnDevice.checkStatus()` (`UNAVAILABLE`, `DOWNLOADABLE`,
`DOWNLOADING`, `AVAILABLE`), calls `download()` early, and can `warmUp()` (Kotlin
only). Only single-turn text (plus one bitmap) runs on device. `countTokens` is
not reliable across the two paths. Only **English and Korean** are validated
on device (§7 for P9).

Source: https://firebase.google.com/docs/ai-logic/hybrid/android/get-started

---

## 2. Structured output on the device path

**Supported, with a constraint that changes T3.1.** JSON objects and enums work
on device, but in the three modes that can touch the device (`ONLY_ON_DEVICE`,
`PREFER_ON_DEVICE`, `PREFER_IN_CLOUD`) the schema **must** be a Kotlin
`@Serializable @Generable` data class compiled by the Firebase KSP processor;
a hand-built `JsonSchema` is accepted only by `ONLY_IN_CLOUD`. Root-level enums
are not supported on device; an enum must be a property of a `@Generable`
class. Calls are `generateObject(schema, prompt)` and `getObject()` (nullable);
the raw JSON is in the response text. On fallback the SDK sends the same
schema to the cloud with `responseMimeType` JSON, so one class serves both
paths. What happens when the model's output fails the schema is not
documented; `getObject()` returning null is the only hint, so core must keep
validating the raw text (T3.1 already says so). Kotlin only; Java gets no
on-device structured output.

Supported constructs (ML Kit's page, which the Firebase SDK sits on): nested
`@Generable` classes and lists of them, nullable properties, `@Guide`
descriptions, `enumValues` on `String` and `List<String>`, numeric
`minimum`/`maximum`, `minItems`/`maxItems`. Not supported: recursive types. No
string-length constraint is listed, so "one-line reason" is enforced by core,
not by the schema. ProGuard/R8 must keep the annotated classes. The schema's
instructions count against the input budget. Whether the device supports
structured output at all is checked at run time
(`isStructuredOutputFeatureAvailable()`).

Consequences: the verdict schema (T3.1) is authored once in Rust as the
contract, mirrored by a hand-written `@Generable` class in T5.3, and the family
id is a plain string (the family set is data, not a compile-time enum); the
verdict can be a wrapped enum or a `String` with `enumValues`.

Sources:
- https://firebase.google.com/docs/ai-logic/hybrid/android/generate-structured-output (Experimental; KSP processor 17.0.0)
- https://developers.google.com/ml-kit/genai/prompt/android/structured-output (labelled alpha; `genai-schema-compiler` 1.0.0-alpha1)

---

## 3. Prompt size on Nano 4, and `PROMPT_TOKEN_BUDGET`

**The cap.** Firebase states the whole on-device request is limited to
**4,000 tokens** (about 3,000 English words), and discourages outputs beyond
about 256 tokens. ML Kit's Prompt API page says the same for input ("under 4000
tokens"). Neither page gives a different window for Nano 4; the older
experimental-access figure of 12,000 tokens is for a superseded API. Whether
the 4,000 counts the output as well is worded differently on the two pages
(Firebase: the request; ML Kit: the input), so plan for the stricter reading.

Sources:
- https://firebase.google.com/docs/ai-logic/hybrid/android/get-started (limits section)
- https://developers.google.com/ml-kit/genai/prompt/android/get-started (`genai-prompt` 1.0.0-beta4)

**What the budget must hold.** `limits::PROMPT_TOKEN_BUDGET` bounds only the
definitions projection (`prompt_projection`), but the device cap covers the
instruction, the projection, the message, the engine's floor and signals, and
the generated schema instructions. A working split (estimates in core's
`estimate_tokens` units; the schema's real cost is unknown until T5.3 counts
it on a phone):

| Part | Tokens |
|---|---|
| instruction and answer rules | ~300 |
| schema instructions added by the SDK | ~150 (unmeasured) |
| floor, signals, message (T3.1 truncates long OCR text) | ≤ 1,000 |
| headroom for tokenizer error | ~550 |
| **definitions projection** | **≤ 2,000** |

**The current 4,000 is too high**: a projection at that size leaves nothing
for the message. Recommend **2,000**.

**What 40 families cost today.** An offline estimate (a script that builds
synthetic packs against the T1.1 draft `Family` and mirrors
`prompt_projection` and `estimate_tokens`) gives about 66 tokens per family
with 160-character explanations and 93 with every field at its limit: **about
2,670 tokens for 40 typical English families**, 3,720 at the limits, 4,464 for
48 at the limits. So 40 families do not fit 2,000 as the projection stands.
Either the projection carries a shorter cue than the full explanation (about
100 characters gives ~50 tokens a family, ~2,000 for 40), or it leaves the
explanation out (the name and `asks` already say what the family is), or the
prompt carries only the families the scan came close to. That is T1.1's and
T3.1's call; T2.2 should ask Carbon for short explanations either way.

---

## 4. Nano 4 devices, and the phone for the video

**The list.** ML Kit's GenAI overview has a "custom generation and agents"
device table by model. Its Gemini Nano 4 column (abridged): Google Pixel 10,
10 Pro, 10 Pro XL, 10 Pro Fold and the Pixel 11 family; Samsung Galaxy S25 and
S26 series, Z Flip7/8, Z Fold7/8; OnePlus 13, 13s, 15, 15R; OPPO Find X8, X9,
X10 and N5/N6 series; vivo X200 and X300 series; Honor Magic 7 and 8 series;
Motorola Edge 70 Pro and Razr Ultra models; Xiaomi 15T Pro and 17T Pro; iQOO
13 and 15; realme GT 7 Pro and GT 8 Pro; Sony Xperia 1 VIII; Sharp AQUOS R11;
some tablets. Pixel 9 is listed under Nano 3, not 4. The page warns that the
model on a given phone varies with RAM, OS version and AICore updates, and
that `getBaseModelName()` reports what is actually installed.

Source: https://developers.google.com/ml-kit/genai (the custom generation device table)

**Where the sources disagree.** Firebase's configuration page describes Nano 4
("Full" and "Fast") only as **preview** categories (`PREVIEW`,
`PREVIEW_FAST`) that need enrolment in the **AICore Developer Preview**, with
`STABLE` giving Nano 3 or 2. The Android blog posts from I/O also present Nano 4
as preview, with production on flagship phones to follow. ML Kit's table lists
Nano 4 phones without saying stable or preview. The AICore Developer Preview
page gives the enrolment (a Google group, the AICore testing programme,
updating AICore to its beta, Wi-Fi download of a preview model) and warns that
preview models may be slower, less accurate and less stable; it names no models
and no context window.

Sources:
- https://firebase.google.com/docs/ai-logic/hybrid/android/configuration-options (model categories)
- https://developers.google.com/ml-kit/genai/aicore-dev-preview
- https://developer.android.com/blog/posts/top-ai-on-android-updates-for-building-intelligent-experiences-from-google-i-o-26

**For the video.** Any phone on the Nano 4 list, preferably a Pixel 10 or a
Galaxy S25/S26 (flagship accelerators; preview models run on a CPU fallback on
other hardware and are "not representative" of production speed). Before
recording: `checkStatus()` is `AVAILABLE`, `getBaseModelName()` names Nano 4
(else set `modelOption = PREVIEW` or `PREVIEW_FAST` and enrol the phone's
account, a user action), and a residue message answers with the network off
and `inferenceSource == ON_DEVICE`. The cloud fallback is recorded on a phone
without Nano (or, untested, the emulator, which has no AICore) showing
`IN_CLOUD`. **Open, device only (T5.3):** whether `STABLE` already gives Nano 4
on the chosen phone, whether the on-device structured-output feature is
available on it, and whether AICore's safety filters refuse scam text.

---

## 5. App Check on AI Logic

**Enforcement is now mandatory.** The AI Logic App Check page says the
console's guided setup has been enforcing App Check for AI Logic automatically,
and that enforcement is now **required** to use AI Logic at all (it can be
postponed only for a limited window). The hackathon brief's "enforced since
early July" understates it. App Check guards the cloud path through Firebase's
proxy; the page says nothing about the on-device path, which makes no network
call.

Production attestation on Android is Play Integrity (or reCAPTCHA
Enterprise); development uses the debug provider. Optional replay protection:
`Firebase.ai(…, useLimitedUseAppCheckTokens = true)` (BoM 34.14.0 or later),
single-use tokens with a five-minute life; worth skipping for the demo, since
each call then spends an attestation.

Source: https://firebase.google.com/docs/ai-logic/app-check

**Play Integrity needs Google Play.** The provider requires linking the
Firebase project's Cloud project in the **Play Console**, and by default App
Check demands the `PLAY_RECOGNIZED` verdict, which an app not published on
Google Play cannot get. A sideloaded APK passes only if that requirement is
turned off in the App Check settings, and the page does not say outright that
it then works. Each app is registered with its signing certificate's SHA-256.
Token life defaults to one hour (30 minutes to 7 days).

Source: https://firebase.google.com/docs/app-check/android/play-integrity-provider (BoM 35.2.0, artifact 20.1.0)

**Debug tokens.** The debug provider logs a token that is then added to the
project's allow list; tokens last until deleted. A preset token can be
injected **only in instrumented tests** (`firebaseAppCheckDebugSecret` with
`DebugAppCheckTestHelper`); for an installed app the token comes from the
device's log. Never commit it or ship the debug provider in a production build.

Source: https://firebase.google.com/docs/app-check/android/debug-provider (artifact 20.1.0)

**Consequence for judges' APK (open, T5.1 and T8.2).** "Ship with a debug
token for judges" has no documented mechanism: a judge's install would log its
own new token, which nobody has allow-listed, so its cloud fallback would fail
App Check. The options are (a) a Play Console account and Play Integrity
with `PLAY_RECOGNIZED` relaxed (a user decision and a fee), (b) a judges' build
whose debug provider is given a known secret through an undocumented path,
which T5.1 must prove before anyone relies on it, or (c) accepting that judges
see the cloud path only in the video. The device path needs no App Check, so a
Nano 4 judge would still get on-device verdicts.

---

## 6. Remote Config limits and the Firestore fallback

**Limits.** 3,000 parameters per template type, 256-character keys, and
**1,000,000 characters across all parameter values in the project**; no
separate per-value limit is documented. 300 stored template versions, older
than 90 days purged. Real-time updates through `addOnConfigUpdateListener`.
The default minimum fetch interval is 12 hours; a lower one is for
development only.

Sources:
- https://firebase.google.com/docs/remote-config/quotas-limits
- https://firebase.google.com/docs/remote-config/parameters
- https://firebase.google.com/docs/remote-config/android/get-started (`firebase-config` 24.0.1, BoM 35.2.0)

**The pack's size** (the offline estimate in §3, compact JSON):

| Shape | 40 families | 48 families |
|---|---|---|
| typical, English only (P0 to P8) | ~50,000 chars | ~60,000 |
| typical, en + hi + ml (P9) | ~72,000 chars, ~116 KB UTF-8 | ~86,000 chars |
| every field at its schema limit, three languages | ~287,000 chars, ~354 KB | ~344,000 chars, ~425 KB |

The draft fixture (`core/tests/fixtures/defs_small.json`, three families,
pretty-printed) is about 1.4 KB a family, in line with the typical row.

**Verdict.** Even the worst case fits Remote Config's project-wide character
budget about three times over, so **one JSON parameter holding the whole pack
works**, with a second parameter for the version. Keep only the current pack
in Remote Config (the 1,000,000 characters are shared by every parameter) and
history in the repository. The Firestore fallback stays a fallback: a document
holds up to 1 MiB, larger than the worst case, and the free quota is 50,000
reads and 20,000 writes a day. Use it only if T5.6 finds a client-side problem
with a large string value, which no page documents.

Source for Firestore: https://firebase.google.com/docs/firestore/quotas

---

## 7. Cloud fallback: free tier and the API key

**Spark plan, Gemini Developer API.** AI Logic's Gemini Developer API provider
works on the no-cost Spark plan as long as no billing account is linked; once
the project is on Blaze, every Gemini call is pay-as-you-go. The other
provider (now named the Agent Platform Gemini API, formerly Vertex AI) needs
Blaze.

Sources:
- https://firebase.google.com/docs/ai-logic/pricing
- https://firebase.google.com/docs/ai-logic/faq-and-troubleshooting

**Free-tier quotas are not published in the docs any more.** The Gemini API
rate-limit page says limits are per project, not per key, that daily limits
reset at midnight Pacific time, and that the active numbers are shown in AI
Studio for the project; it lists no free-tier figures for Flash or Flash-Lite.
AI Logic adds its own limit, 100 requests per minute per user by default,
editable in the Cloud console. T0.5 reads the real numbers for the chosen
model in AI Studio and records them in the handoff log.

Sources:
- https://aistudio.google.com/docs/rate-limits (the old `ai.google.dev` URL redirects here)
- https://firebase.google.com/docs/ai-logic/quotas

**Which cloud model.** The pricing page lists a free tier for every Flash and
Flash-Lite model, including `gemini-3.5-flash-lite` and
`gemini-2.5-flash-lite`; Carbon is not on the free tier. It also says
free-tier content is used to improve Google's products (paid-tier content is
not). **That is a privacy fact the app and README must state**, and it is why
the message sent to the cloud is redacted first (§9).

Source: https://aistudio.google.com/docs/pricing

**The API key question (product.md open question) is closed.** AI Logic no
longer uses a Gemini API key: calls are authorised by a Google-managed
service agent that Firebase provisions, and the auto-created "Gemini Developer
API key" is no longer made or used. What the app ships is the ordinary
Firebase API key from `google-services.json`, which guided setup allow-lists
for the Firebase AI Logic API (`firebasevertexai.googleapis.com`); the Gemini
API itself must never be added to that key. A personal account has no
organisation policy against API keys, so the Developer API provider works and
**the Vertex provider and billing are not needed**. The FAQ does not cover an
organisation that forbids API keys (the lab accounts), so the lab project is
not a candidate for the app.

Source: https://firebase.google.com/docs/ai-logic/faq-and-troubleshooting

**Superseded in part by the T5.3 user decision (review-p5b).** The conclusion above — that the Vertex provider and billing are not needed — was the Developer API reading at research time. The app later moved to the **Vertex AI (Agent Platform Gemini API) backend** at `location=global` (`GenerativeBackend.agentPlatform("global")` in `android/app/src/main/java/app/clarity/android/model/HybridVerdictModel.kt`), with `gemini-4-hydrogen` billed to the personal project's Blaze account. `product.md`'s "AI Logic on the Gemini Developer API + Nano 4" row and its open question about the auto-created Android API key describe the earlier plan; product.md is the user's file, so the discrepancy is recorded in the handoff log rather than edited here.

---

## 8. uniffi and the NDK: an arm64-v8a `.so` for Kotlin

**Versions.**

| Tool | Version | Source |
|---|---|---|
| `uniffi` crate (and `uniffi_bindgen`) | 0.32.2 | https://crates.io/crates/uniffi |
| `cargo-ndk` | 4.1.2 | https://crates.io/crates/cargo-ndk |
| Android NDK | r30 LTS, `30.0.16248370` | https://developer.android.com/ndk/downloads |
| JNA (`net.java.dev.jna:jna`, as `@aar` on Android) | uniffi needs 5.12.0 or later; 5.17.0 is current on Maven Central | https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html |
| Android Gradle Plugin | 8.5.1 or later (16 KB zip alignment) | https://developer.android.com/guide/practices/page-sizes |

**Experiment (offline, scratch directory, nothing committed).** A throwaway
crate with `uniffi = "=0.32.2"` (feature `cli`), `crate-type = ["cdylib",
"lib"]`, edition 2024, a proc-macro `#[uniffi::export] fn assess`, a
`#[derive(uniffi::Record)]` and a `#[derive(uniffi::Enum)]`, built with the
repository's pinned toolchain (1.99.1) for the host. `uniffi-bindgen generate
--library target/release/libprobe_ffi.so --language kotlin` then wrote one
Kotlin file (package `uniffi.probe_ffi`, about 1,080 lines) that loads the
library by the crate name through JNA's `Native.register`, with a `data class`,
an `enum class` and a top-level `fun assess`. So: proc-macros need no UDL file,
library mode reads the bindings from the built library, and uniffi 0.32.2
builds on the pinned toolchain under edition 2024. Bindgen tried to run
`ktlint` and warned when it was absent (harmless; `--no-format` silences it).

**Build steps for T4.1.**
1. `rustup target add aarch64-linux-android`; NDK r30 installed through the SDK
   manager; `ANDROID_NDK_HOME` set (cargo-ndk reads it).
2. `cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release -p clarity-ffi`
   (writes `jniLibs/arm64-v8a/libclarity_ffi.so`).
3. Generate Kotlin from the **host** build of the same crate (library mode),
   with the bindgen binary from the same uniffi version; set the Kotlin package
   in `uniffi.toml`.
4. App: `implementation("net.java.dev.jna:jna:<pinned>@aar")`.

**Known pitfalls.**
- **16 KB pages.** Apps targeting Android 15 or later must support 16 KB pages
  on 64-bit devices for Google Play. NDK r28 and later align by default; Rust
  links through the NDK's clang, so check the result with `llvm-readelf -l`
  (every `LOAD` at `2**14`) rather than assume, and add
  `-C link-arg=-Wl,-z,max-page-size=16384` if not. Package with AGP 8.5.1 or
  later and verify the APK with `zipalign -c -P 16 -v 4`.
- **R8/ProGuard** strips JNA and the generated classes unless kept; the uniffi
  page does not give rules, so T5.1 adds keep rules for `com.sun.jna.**` and
  the generated package (and the `@Generable` classes, §2).
- **JNA on Android** must be the `@aar` artifact, which carries JNA's own
  native libraries per ABI; an arm64-only app needs only that ABI.
- **Library name.** Kotlin loads `lib<crate_name>.so` with hyphens turned into
  underscores; the `.so` and the bindings must come from the same build of the
  same crate, or the contract-version check fails at load.
- **A JVM smoke test (T4.1)** loads the host `.so` with plain JNA (`jna` jar,
  not the `aar`) and `jna.library.path` set; it needs a JDK and Kotlin
  compiler, neither of which the gate has yet.

---

## 9. Changes to the plan

Each item names the text it changes. None is edited here; they go to the
orchestrator.

1. **product.md, Open questions: four close.** Remote Config limit (one JSON
   parameter suffices, §6); the Nano 4 device list (§4); the auto-created API
   key (Developer API provider works on a personal project, no Vertex or
   billing, §7). The Nano 4 question becomes "does `STABLE` give Nano 4 on our
   phone, or must it be enrolled in the AICore Developer Preview" (T5.3).
2. **product.md, Definitions: "a few thousand tokens total".** The device
   request is capped at 4,000 tokens in all, so the projection gets about
   2,000 (§3). **`limits::PROMPT_TOKEN_BUDGET` goes from 4,000 to 2,000**
   (T1.1), and the projection must shrink to fit 40 families (T1.1 and T3.1:
   shorter cue, no explanation, or only near-miss families). T2.2 asks Carbon
   for explanations of about 100 characters.
3. **product.md, Definitions: "pack in Firestore if the payload limit
   bites".** It does not bite: Remote Config carries the pack; Firestore is
   only a contingency (T5.6).
4. **T3.1: the verdict schema.** On the device path the schema must be a
   Kotlin `@Generable` class compiled by KSP; JSON Schema from Rust cannot be
   passed. The Rust contract stays the source of truth; T5.3 mirrors it by
   hand; the family id is a string, not an enum; length limits are enforced
   by core, not the schema. "Shared with Kotlin through P4" becomes "mirrored
   in Kotlin by T5.3, checked by a test that round-trips a sample".
5. **T3.1 and T5.3: redaction and the path.** With a `PREFER_` mode the app
   learns the path only after the answer, so it cannot redact "where the path
   is cloud". Either always send the redacted message (simplest; the model
   needs no OTP digits or account numbers) or route explicitly with two model
   instances (`ONLY_ON_DEVICE` when `checkStatus()` is `AVAILABLE`, else
   `ONLY_IN_CLOUD` with the redacted text). Recommendation: always redact, keep
   `PREFER_ON_DEVICE`, which is also the clearest showcase of the SDK's own
   hybrid routing. The free tier's use of content to improve Google products
   goes in the README and the consent text (T8.1, T5.4).
6. **T5.1: artifacts and minSdk.** Pin the versions in §1, with
   `firebase-ai-ondevice` explicit (outside the BoM), the KSP processor, JNA
   `@aar`, AGP 8.5.1 or later; `minSdk` 26.
7. **T5.1 and T8.2: App Check for judges.** Play Integrity requires a Play
   Console link and, by default, a Play-recognised install; the debug token
   cannot be preset in an installed app by any documented route (§5). The
   user decides between a Play Console account, an undocumented preset-secret
   build that T5.1 must prove, or cloud verdicts shown only in the video. The
   hackathon brief's "enforced since early July" should read "required".
8. **T5.3: preconditions.** Check and download the on-device model at start-up,
   warm it up, run only in the foreground, back off on `BUSY`; record
   `inferenceSource`; name a cloud model explicitly (a free-tier Flash-Lite).
9. **T0.5: record the free-tier limits** for the chosen cloud model from AI
   Studio, and keep the Firebase project on Spark (no billing linked).
10. **P9: on-device Hindi and Malayalam are unvalidated** (English and Korean
    only), and Indic text costs about twice the tokens. P9 must measure on a
    device or route those languages to the cloud.
11. **T4.1: build notes.** uniffi 0.32.2 proc-macros in library mode, cargo-ndk
    4.1.2, NDK r30 LTS, the 16 KB check, and a JDK plus Kotlin compiler for
    the JVM smoke test (not in the gate today).
12. **T0.4's Done-when** asks for "doc URL and date read"; the brief and the
    diary rule forbid dates, so sources carry the page's version label
    instead.

## 10. Open questions only a device can answer

- Does `STABLE` give Nano 4 on the chosen phone (`getBaseModelName()`), or is
  AICore Developer Preview enrolment needed? (T5.3, user for enrolment)
- Is on-device structured output available on that phone, and how many tokens
  do the SDK's schema instructions add? (T5.3)
- Do AICore's safety filters block or blank a prompt full of scam text? (T5.3)
- Latency of one verdict on device, cold and warm. (T5.3)
- Does `PREFER_ON_DEVICE` fall back to the cloud when the model is
  `DOWNLOADABLE` but not downloaded, and when AICore returns `BUSY`? The docs
  cover only "unavailable". (T5.3)
- Does the emulator, with no AICore, fall back cleanly, so it can stand in for
  a non-Nano phone? (T5.3)
- Can a sideloaded judges' APK pass App Check by any route? (T5.1)

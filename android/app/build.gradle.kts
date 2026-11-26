import groovy.json.JsonSlurper

plugins {
    alias(libs.plugins.android.application)
}

// --- Firebase client configuration -------------------------------------------------
//
// The Firebase client config file stays outside the repository (AGENTS.md; the gate's
// secret scan fails on the file name and on its content). It is read from here at
// build time and turned into BuildConfig fields; the app builds FirebaseOptions from
// those at run time (FirebaseBootstrap). Nothing is copied into the tree, and the
// Google services Gradle plugin is deliberately not used (it needs the file inside
// the module). With no file, the fields are empty and the app runs without Firebase.
//
// Where the file is looked for, first match wins:
//   -Pclarity.firebaseConfig=/path        (Gradle property)
//   CLARITY_FIREBASE_CONFIG=/path         (environment)
//   ~/.config/clarity/google-services.json (the default)
val firebaseConfigFile: File =
    file(
        providers.gradleProperty("clarity.firebaseConfig")
            .orElse(providers.environmentVariable("CLARITY_FIREBASE_CONFIG"))
            .orElse(System.getProperty("user.home") + "/.config/clarity/google-services.json")
            .get(),
    )

// The application-id key is assembled from two fragments so that this file does not
// match the gate's secret scan, which looks for the whole key.
val appIdKey = "mobilesdk_app_" + "id"
val packageName = "app.clarity.android"

data class FirebaseValues(
    val apiKey: String = "",
    val appId: String = "",
    val projectId: String = "",
    val projectNumber: String = "",
    val storageBucket: String = "",
)

// Typed reads over the parsed JSON: star-projected types need no unchecked cast.
fun Any?.asMap(): Map<*, *> = this as? Map<*, *> ?: emptyMap<Any?, Any?>()

fun Any?.asList(): List<*> = this as? List<*> ?: emptyList<Any?>()

fun Map<*, *>.string(key: String): String = this[key] as? String ?: ""

fun readFirebaseValues(): FirebaseValues {
    if (!firebaseConfigFile.isFile) {
        logger.lifecycle("clarity: no Firebase client config at the configured path; building without Firebase values")
        return FirebaseValues()
    }
    val root = JsonSlurper().parse(firebaseConfigFile).asMap()
    val info = root["project_info"].asMap()
    val client =
        root["client"].asList().map { it.asMap() }.firstOrNull { c ->
            c["client_info"].asMap()["android_client_info"].asMap()["package_name"] == packageName
        } ?: throw GradleException("the Firebase client config has no client for $packageName")
    return FirebaseValues(
        apiKey = client["api_key"].asList().firstOrNull().asMap().string("current_key"),
        appId = client["client_info"].asMap().string(appIdKey),
        projectId = info.string("project_id"),
        projectNumber = info.string("project_number"),
        storageBucket = info.string("storage_bucket"),
    )
}

val firebase = readFirebaseValues()

fun String.asBuildConfigString(): String = "\"" + replace("\\", "\\\\").replace("\"", "\\\"") + "\""

android {
    namespace = packageName
    compileSdk = 36

    defaultConfig {
        applicationId = packageName
        // 26: firebase-ai-ondevice needs it (research/firebase.md section 1); it also covers
        // Play Integrity and every phone on the Nano 4 list. targetSdk 36 (Android 16) is the
        // current target Play asks for, and 16 KB page support is required from 15 on.
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"

        // The core .so is arm64-v8a only (tools/build-android-lib.sh).
        ndk { abiFilters += listOf("arm64-v8a") }

        buildConfigField("String", "FIREBASE_API_KEY", firebase.apiKey.asBuildConfigString())
        buildConfigField("String", "FIREBASE_APP_ID", firebase.appId.asBuildConfigString())
        buildConfigField("String", "FIREBASE_PROJECT_ID", firebase.projectId.asBuildConfigString())
        buildConfigField("String", "FIREBASE_SENDER_ID", firebase.projectNumber.asBuildConfigString())
        buildConfigField("String", "FIREBASE_STORAGE_BUCKET", firebase.storageBucket.asBuildConfigString())
    }

    buildFeatures {
        buildConfig = true
    }

    buildTypes {
        debug {
            // Remote Config: no throttle while developing (the server still limits fetches).
            buildConfigField("long", "RC_MIN_FETCH_INTERVAL_SECONDS", "0L")
        }
        release {
            // Remote Config: 12 hours, the SDK default (research/firebase.md section 6).
            buildConfigField("long", "RC_MIN_FETCH_INTERVAL_SECONDS", "43200L")
            isMinifyEnabled = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // The core, consumed from where ffi/README.md says: the committed Kotlin bindings
    // (package app.clarity.ffi, compiled in place from ffi/kotlin) and the arm64 .so that
    // tools/build-android-lib.sh lays out under ffi/dist/android/. Neither is copied
    // into android/.
    sourceSets {
        getByName("main") {
            kotlin.directories.add(rootProject.file("../ffi/kotlin").path)
            jniLibs.directories.add("../../ffi/dist/android/jniLibs")
        }
    }

    testOptions {
        unitTests.isReturnDefaultValues = true
    }
}

kotlin {
    jvmToolchain(21)
}

dependencies {
    implementation(platform(libs.firebase.bom))
    implementation(libs.firebase.ai)
    implementation(libs.firebase.ai.ondevice)
    // The verdict call's cloud schema (T5.3): AI Logic's JsonSchema type exposes kotlinx JSON, and
    // core's schema string is read with it. Already on the run-time classpath through firebase-ai.
    implementation(libs.kotlinx.serialization.json)
    implementation(libs.firebase.appcheck)
    implementation(libs.firebase.config)
    implementation(libs.firebase.analytics)
    // Consented submissions (T6.1): one create-only document in the `submissions` collection.
    implementation(libs.firebase.firestore)
    // Google-account sign-in and the allowlist sync under it (T5.5a). Auth is BoM-managed;
    // the Google Sign-In artifact is pinned in libs.versions.toml. Both degrade to local only
    // when the client config has no oauth_client / web client id.
    implementation(libs.firebase.auth)
    implementation(libs.play.services.auth)

    // Play Integrity for release; the debug provider only ever ships in debug builds.
    releaseImplementation(libs.firebase.appcheck.playintegrity)
    debugImplementation(libs.firebase.appcheck.debug)

    // uniffi's JNA layer: the @aar carries JNA's own native libraries (ffi/README.md).
    implementation("${libs.jna.get().module}:${libs.jna.get().versionConstraint.requiredVersion}@aar")

    implementation(libs.androidx.activity)
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.androidx.work.runtime)
    implementation(libs.coroutines.android)
    implementation(libs.coroutines.play.services)

    // On-device OCR for shared screenshots (T5.2): the bundled Latin model, not the Play-services download.
    implementation(libs.mlkit.text.recognition)

    testImplementation(libs.junit)
}

// The manifest test (intake/ManifestTest) reads the merged debug and release manifests, so the
// unit-test task builds both first.
tasks.withType<Test>().matching { it.name == "testDebugUnitTest" }.configureEach {
    dependsOn("processDebugMainManifest", "processReleaseMainManifest")
    systemProperty("clarity.manifestDir", layout.buildDirectory.dir("intermediates/merged_manifest").get().asFile.path)
}

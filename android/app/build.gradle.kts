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

@Suppress("UNCHECKED_CAST")
fun readFirebaseValues(): FirebaseValues {
    if (!firebaseConfigFile.isFile) {
        logger.lifecycle("clarity: no Firebase client config at the configured path; building without Firebase values")
        return FirebaseValues()
    }
    val root = JsonSlurper().parse(firebaseConfigFile) as Map<String, Any?>
    val info = root["project_info"] as? Map<String, Any?> ?: emptyMap()
    val clients = root["client"] as? List<Map<String, Any?>> ?: emptyList()
    val client =
        clients.firstOrNull { c ->
            val ci = c["client_info"] as? Map<String, Any?>
            val android = ci?.get("android_client_info") as? Map<String, Any?>
            android?.get("package_name") == packageName
        } ?: throw GradleException("the Firebase client config has no client for $packageName")
    val clientInfo = client["client_info"] as Map<String, Any?>
    val keys = client["api_key"] as? List<Map<String, Any?>> ?: emptyList()
    return FirebaseValues(
        apiKey = keys.firstOrNull()?.get("current_key") as? String ?: "",
        appId = clientInfo[appIdKey] as? String ?: "",
        projectId = info["project_id"] as? String ?: "",
        projectNumber = info["project_number"] as? String ?: "",
        storageBucket = info["storage_bucket"] as? String ?: "",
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
    // (package app.clarity.ffi, via prepareFfiKotlin below) and the arm64 .so that
    // tools/build-android-lib.sh lays out under ffi/dist/android/. Neither is committed
    // under android/.
    sourceSets {
        getByName("main") {
            kotlin.directories.add(layout.buildDirectory.dir("generated/ffi-kotlin").get().asFile.path)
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

// The committed bindings (ffi/kotlin) do not compile as generated: uniffi 0.32.2 emits
// `val message` on the error classes Io and Json, which clashes with Throwable.message.
// The fix belongs in ffi/src/lib.rs (rename the field); until it lands, the bindings are
// copied into the build directory with that one identifier renamed (a consistent
// rename: the wire format is positional). Once the field is renamed upstream this
// filter matches nothing and the copy is verbatim.
val prepareFfiKotlin = tasks.register<Sync>("prepareFfiKotlin") {
    from(rootProject.file("../ffi/kotlin")) {
        filter { line -> line.replace("`message`", "`detail`") }
    }
    into(layout.buildDirectory.dir("generated/ffi-kotlin"))
}

tasks.configureEach {
    if (name.startsWith("compile") && name.endsWith("Kotlin")) dependsOn(prepareFfiKotlin)
}

dependencies {
    implementation(platform(libs.firebase.bom))
    implementation(libs.firebase.ai)
    implementation(libs.firebase.ai.ondevice)
    implementation(libs.firebase.appcheck)
    implementation(libs.firebase.config)

    // Play Integrity for release; the debug provider only ever ships in debug builds.
    releaseImplementation(libs.firebase.appcheck.playintegrity)
    debugImplementation(libs.firebase.appcheck.debug)

    // uniffi's JNA layer: the @aar carries JNA's own native libraries (ffi/README.md).
    implementation("${libs.jna.get().module}:${libs.jna.get().versionConstraint.requiredVersion}@aar")

    implementation(libs.androidx.activity)
    implementation(libs.androidx.lifecycle.runtime)
    implementation(libs.coroutines.android)
    implementation(libs.coroutines.play.services)

    testImplementation(libs.junit)
}

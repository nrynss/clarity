package app.clarity.android

import android.content.Context
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions

/**
 * The Firebase client values, supplied at build time from the file outside the
 * repository (see app/build.gradle.kts) as BuildConfig fields. Kept free of Android
 * types so it is unit-testable.
 */
data class FirebaseValues(
    val apiKey: String,
    val appId: String,
    val projectId: String,
    val senderId: String,
    val storageBucket: String,
) {
    /** Only the three values Firebase cannot start without. */
    val isComplete: Boolean get() = apiKey.isNotBlank() && appId.isNotBlank() && projectId.isNotBlank()

    companion object {
        fun fromBuildConfig() =
            FirebaseValues(
                apiKey = BuildConfig.FIREBASE_API_KEY,
                appId = BuildConfig.FIREBASE_APP_ID,
                projectId = BuildConfig.FIREBASE_PROJECT_ID,
                senderId = BuildConfig.FIREBASE_SENDER_ID,
                storageBucket = BuildConfig.FIREBASE_STORAGE_BUCKET,
            )
    }
}

/**
 * FirebaseApp is initialised by hand from FirebaseOptions: the usual resource-based
 * route needs the client config file inside the module, which the repository forbids.
 */
object FirebaseBootstrap {
    /** The initialised default app, or null when this build has no Firebase values. */
    fun init(context: Context, values: FirebaseValues = FirebaseValues.fromBuildConfig()): FirebaseApp? {
        if (!values.isComplete) return null
        FirebaseApp.getApps(context).firstOrNull()?.let { return it }
        val options =
            FirebaseOptions.Builder()
                .setApiKey(values.apiKey)
                .setApplicationId(values.appId)
                .setProjectId(values.projectId)
                .apply {
                    if (values.senderId.isNotBlank()) setGcmSenderId(values.senderId)
                    if (values.storageBucket.isNotBlank()) setStorageBucket(values.storageBucket)
                }
                .build()
        return FirebaseApp.initializeApp(context, options)
    }
}

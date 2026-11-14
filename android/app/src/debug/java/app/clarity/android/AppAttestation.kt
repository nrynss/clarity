package app.clarity.android

import android.content.Context
import android.util.Log
import com.google.firebase.FirebaseApp
import com.google.firebase.appcheck.FirebaseAppCheck
import com.google.firebase.appcheck.debug.DebugAppCheckProviderFactory
import java.io.File

/**
 * Debug builds attest with the debug provider. The provider's registered secret is
 * never in the build: it is handed to the installed app from outside the repository
 * (android/README.md gives the command) as a one-shot file in the app's private
 * storage, which [DevSecretHandoff] moves into the provider's own store and deletes.
 */
object AppAttestation {
    const val PROVIDER = "debug"

    fun install(context: Context, app: FirebaseApp) {
        DevSecretHandoff.apply(context, app)
        FirebaseAppCheck.getInstance(app)
            .installAppCheckProviderFactory(DebugAppCheckProviderFactory.getInstance())
    }
}

/**
 * Moves the secret from `files/dev-secret` into the SharedPreferences store the debug
 * provider reads (the documented route for an installed app is the device log, which
 * cannot carry a known token; this store is the SDK's own persistence and its name and
 * key are read from the artifact, not documented). The value is never logged.
 */
internal object DevSecretHandoff {
    private const val TAG = "ClarityBoot"
    private const val HANDOFF_FILE = "dev-secret"
    private const val STORE_PREFIX = "com.google.firebase.appcheck.debug.store."
    private const val STORE_KEY = "com.google.firebase.appcheck.debug.DEBUG_SECRET"

    fun apply(context: Context, app: FirebaseApp) {
        val file = File(context.filesDir, HANDOFF_FILE)
        if (!file.isFile) return
        val secret = file.readText().trim()
        file.delete()
        if (secret.isEmpty()) return
        context
            .getSharedPreferences(STORE_PREFIX + app.persistenceKey, Context.MODE_PRIVATE)
            .edit()
            .putString(STORE_KEY, secret)
            .commit()
        Log.i(TAG, "app-check: provider secret handed over from the one-shot file")
    }
}

package app.clarity.android

import android.app.Application
import android.util.Log
import app.clarity.android.allowlist.PersonalAllowlist
import app.clarity.android.definitions.Definitions
import app.clarity.android.submit.FirestoreSubmission

class ClarityApp : Application() {
    override fun onCreate() {
        super.onCreate()
        // T5.5: the intake engine reads the allowlist from this store on every message.
        PersonalAllowlist.init(this)
        val app = FirebaseBootstrap.init(this)
        // The bundled definitions pack is the offline fallback (T5.6): load it whether or
        // not Firebase is configured; the Remote Config refresh is best effort and never
        // blocks intake.
        Definitions.start(this, app)
        if (app == null) {
            Log.w(BootChecks.TAG, "firebase: not configured in this build (no client values); running without it")
            return
        }
        AppAttestation.install(app)
        // T6.1: Firestore on this same app, so the SDK attaches the App Check token itself.
        FirestoreSubmission.init(app)
        Log.i(BootChecks.TAG, "firebase: initialised; app-check provider=${AppAttestation.PROVIDER}")
    }
}

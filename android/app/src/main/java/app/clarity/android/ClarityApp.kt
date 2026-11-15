package app.clarity.android

import android.app.Application
import android.util.Log
import app.clarity.android.definitions.Definitions

class ClarityApp : Application() {
    override fun onCreate() {
        super.onCreate()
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
        Log.i(BootChecks.TAG, "firebase: initialised; app-check provider=${AppAttestation.PROVIDER}")
    }
}

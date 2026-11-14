package app.clarity.android

import android.app.Application
import android.util.Log

class ClarityApp : Application() {
    override fun onCreate() {
        super.onCreate()
        val app = FirebaseBootstrap.init(this)
        if (app == null) {
            Log.w(BootChecks.TAG, "firebase: not configured in this build (no client values); running without it")
            return
        }
        AppAttestation.install(this, app)
        Log.i(BootChecks.TAG, "firebase: initialised; app-check provider=${AppAttestation.PROVIDER}")
    }
}

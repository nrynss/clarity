package app.clarity.android

import android.content.Context
import com.google.firebase.FirebaseApp
import com.google.firebase.appcheck.FirebaseAppCheck
import com.google.firebase.appcheck.playintegrity.PlayIntegrityAppCheckProviderFactory

/**
 * Release builds attest with Play Integrity. The project's Play Console link and the
 * signing certificate registration are console steps; by default Play Integrity asks for
 * a Play-recognised install (dev-diary/research/firebase.md section 5).
 */
object AppAttestation {
    const val PROVIDER = "play-integrity"

    @Suppress("UNUSED_PARAMETER")
    fun install(context: Context, app: FirebaseApp) {
        FirebaseAppCheck.getInstance(app)
            .installAppCheckProviderFactory(PlayIntegrityAppCheckProviderFactory.getInstance())
    }
}

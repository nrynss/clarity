package app.clarity.android.allowlist

import android.util.Log
import app.clarity.android.auth.FirebaseGoogleAuth
import app.clarity.android.auth.FixedSignInConfig
import app.clarity.android.auth.SignedOutGateway
import app.clarity.android.auth.signInIsConfigured
import com.google.firebase.FirebaseApp
import com.google.firebase.firestore.FirebaseFirestore

private const val TAG = "ClarityAllowlist"

/**
 * Builds the real sync graph from the app's Firebase app and the web client id string. Called
 * from the allowlist screen once the app is up. When either is missing — the local client
 * config has no `oauth_client` and no api key — sign-in is unavailable: the gateway stays
 * signed out, there is no sink, and [PersonalAllowlist.syncNow] writes nothing. The local
 * allowlist is unaffected in every case.
 */
object AllowlistSyncWiring {
    fun configure(app: FirebaseApp?, webClientId: String) {
        if (!signInIsConfigured(app != null, webClientId)) {
            PersonalAllowlist.configureSync(null, SignedOutGateway)
            Log.i(TAG, "sync: Google Sign-In not configured in this build; local-only allowlist")
            return
        }
        val repository = PersonalAllowlist.repositoryOrNull() ?: return
        val auth = FirebaseGoogleAuth(app, FixedSignInConfig(webClientId))
        val sink =
            try {
                FirestoreAllowlistStore(FirebaseFirestore.getInstance(app!!))
            } catch (e: Exception) {
                Log.w(TAG, "sync: Firestore unavailable (${e.javaClass.simpleName}); local-only allowlist")
                PersonalAllowlist.configureSync(null, auth)
                return
            }
        PersonalAllowlist.configureSync(AllowlistSync(auth, repository, sink), auth)
        Log.i(TAG, "sync: wired to Firestore under the signed-in account")
    }
}

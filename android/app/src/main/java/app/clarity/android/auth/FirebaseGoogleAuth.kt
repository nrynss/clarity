package app.clarity.android.auth

import android.content.Context
import android.content.Intent
import android.util.Log
import app.clarity.android.R
import com.google.android.gms.auth.api.signin.GoogleSignIn
import com.google.android.gms.auth.api.signin.GoogleSignInOptions
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.auth.FirebaseAuth
import com.google.firebase.auth.GoogleAuthProvider

private const val TAG = "ClarityAuth"

/** Reads the web client id from a string resource supplied by the build, not from code. */
class ResourceSignInConfig(context: Context) : SignInConfig {
    private val value = context.getString(R.string.auth_web_client_id).trim()
    override fun webClientId(): String = value
}

/**
 * Firebase Auth with Google Sign-In. Construction touches no SDK, so a JVM test never loads
 * the Google or Firebase classes. Every SDK call is guarded: when there is no Firebase app or
 * no web client id (the local config has no `oauth_client`), [isConfigured] is false,
 * [currentAccount] is null and [signInIntent] logs one clear reason and returns null. The app
 * stays local only — no crash, no write.
 *
 * Only the opaque uid is ever read from the account. No e-mail or display name is requested or
 * logged.
 */
class FirebaseGoogleAuth(
    private val app: FirebaseApp?,
    private val config: SignInConfig,
) : AuthGateway {
    override fun isConfigured(): Boolean = signInIsConfigured(app != null, config.webClientId())

    override fun currentAccount(): SignedInAccount? {
        val a = app ?: return null
        return try {
            FirebaseAuth.getInstance(a).currentUser?.uid?.let(::SignedInAccount)
        } catch (e: Exception) {
            Log.w(TAG, "auth: current user unavailable (${e.javaClass.simpleName})")
            null
        }
    }

    /** The Google Sign-In intent; null with a logged reason when this build cannot sign in. */
    fun signInIntent(context: Context): Intent? {
        if (!isConfigured()) {
            Log.w(TAG, "auth: Google Sign-In not configured (no web client id); staying local only")
            return null
        }
        return try {
            val options =
                GoogleSignInOptions.Builder(GoogleSignInOptions.DEFAULT_SIGN_IN)
                    .requestIdToken(config.webClientId())
                    .build()
            GoogleSignIn.getClient(context, options).signInIntent
        } catch (e: Exception) {
            Log.w(TAG, "auth: sign-in intent unavailable (${e.javaClass.simpleName})")
            null
        }
    }

    /** The Google id token from the sign-in result, or null when it is missing or unreadable. */
    fun idTokenFrom(data: Intent?): String? {
        if (data == null) return null
        return try {
            Tasks.await(GoogleSignIn.getSignedInAccountFromIntent(data)).idToken
        } catch (e: Exception) {
            Log.w(TAG, "auth: sign-in result unreadable (${e.javaClass.simpleName})")
            null
        }
    }

    /** Exchanges the id token for a Firebase credential and signs in; the opaque uid or null. */
    fun completeSignIn(idToken: String): SignedInAccount? {
        val a = app ?: return null
        return try {
            val credential = GoogleAuthProvider.getCredential(idToken, null)
            val result = Tasks.await(FirebaseAuth.getInstance(a).signInWithCredential(credential))
            result.user?.uid?.let(::SignedInAccount)
        } catch (e: Exception) {
            Log.w(TAG, "auth: Firebase sign-in failed (${e.javaClass.simpleName})")
            null
        }
    }

    fun signOut() {
        val a = app ?: return
        try {
            FirebaseAuth.getInstance(a).signOut()
        } catch (e: Exception) {
            Log.w(TAG, "auth: sign-out failed (${e.javaClass.simpleName})")
        }
    }
}

package app.clarity.android.auth

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import app.clarity.android.R
import app.clarity.android.allowlist.PersonalAllowlist
import com.google.firebase.FirebaseApp
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val TAG = "ClarityAuth"

/** Contains a synchronous background-sync failure and logs only its class name. */
internal fun runInitialSyncSafely(sync: () -> Unit, log: (String) -> Unit = {}) {
    try {
        sync()
    } catch (e: Exception) {
        log(e.javaClass.simpleName)
    }
}

/** Finishes sign-in first, then starts the optional first sync without holding the screen open. */
internal fun finishSignInAndStartSync(
    scope: CoroutineScope,
    account: SignedInAccount?,
    sync: () -> Unit,
    onFinished: (Boolean) -> Unit,
): Job? {
    onFinished(account != null)
    return if (account == null) null else scope.launch(Dispatchers.IO) {
        runInitialSyncSafely(sync) { Log.w(TAG, "initial sync failed ($it)") }
    }
}

/**
 * The Google sign-in entry (T5.5a), launched from the allowlist screen and unexported. It
 * delegates every SDK call to [FirebaseGoogleAuth]; when sign-in is not configured it shows a
 * short message and finishes without writing anything. On success it signs in, starts one
 * background sync and returns without waiting for it, leaving the phone's own data untouched.
 */
class SignInActivity : ComponentActivity() {
    private lateinit var auth: FirebaseGoogleAuth

    private val signInLauncher =
        registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            onSignInResult(result.resultCode, result.data)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        auth = FirebaseGoogleAuth(FirebaseApp.getApps(this).firstOrNull(), ResourceSignInConfig(this))
        val intent = auth.signInIntent(this)
        if (intent == null) {
            val message =
                TextView(this).apply {
                    text = getString(R.string.auth_sign_in_unavailable)
                    setPadding(48, 48, 48, 48)
                }
            setContentView(message)
            return
        }
        signInLauncher.launch(intent)
    }

    private fun onSignInResult(resultCode: Int, data: Intent?) {
        if (resultCode != Activity.RESULT_OK) {
            setResult(Activity.RESULT_CANCELED)
            finish()
            return
        }
        lifecycleScope.launch {
            val account =
                withContext(Dispatchers.IO) {
                    val idToken = auth.idTokenFrom(data)
                    if (idToken == null) null else auth.completeSignIn(idToken)
                }
            finishSignInAndStartSync(syncScope, account, { PersonalAllowlist.syncNow() }) { signedIn ->
                setResult(if (signedIn) Activity.RESULT_OK else Activity.RESULT_CANCELED)
                finish()
            }
        }
    }

    private companion object {
        val syncScope =
            CoroutineScope(
                SupervisorJob() + Dispatchers.IO + CoroutineExceptionHandler { _, error ->
                    Log.w(TAG, "initial sync escaped (${error.javaClass.simpleName})")
                },
            )
    }
}

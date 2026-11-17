package app.clarity.android.auth

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.lifecycle.lifecycleScope
import app.clarity.android.R
import app.clarity.android.allowlist.PersonalAllowlist
import com.google.firebase.FirebaseApp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The Google sign-in entry (T5.5a), launched from the allowlist screen and unexported. It
 * delegates every SDK call to [FirebaseGoogleAuth]; when sign-in is not configured it shows a
 * short message and finishes without writing anything. On success it signs in, syncs the
 * current allowlist once and returns, leaving the phone's own data untouched.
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
            val signedIn =
                withContext(Dispatchers.IO) {
                    val idToken = auth.idTokenFrom(data)
                    val account = if (idToken == null) null else auth.completeSignIn(idToken)
                    if (account != null) PersonalAllowlist.syncNow()
                    account
                }
            setResult(if (signedIn != null) Activity.RESULT_OK else Activity.RESULT_CANCELED)
            finish()
        }
    }
}

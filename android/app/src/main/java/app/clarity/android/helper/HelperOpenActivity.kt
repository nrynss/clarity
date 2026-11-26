package app.clarity.android.helper

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import app.clarity.android.MainActivity
import app.clarity.android.R
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeSeam
import app.clarity.android.intake.IntakeSource

/**
 * Where a tap on a helper notification lands (not exported; only the helper's own pending
 * intents open it). A warning whose verdict is known opens the verdict screen on it at once; a
 * "Tap to check" message is checked here, in the foreground, where the on-device model and the
 * network are allowed, on the same intake path as a pasted message with its From. When the app
 * was restarted since, the message is gone from memory (it is never stored) and the home screen
 * says so.
 */
class HelperOpenActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val id = intent.getIntExtra(EXTRA_ENTRY, -1)
        HelperNotifier.cancel(this, id)
        val entry = HelperInbox.peek(id)
        if (entry == null) {
            Log.i(HelperListener.TAG, "HELPER open: message no longer in memory")
            Toast.makeText(this, R.string.helper_gone, Toast.LENGTH_LONG).show()
            startActivity(Intent(this, MainActivity::class.java))
            finish()
            return
        }
        val known = entry.result
        if (known != null) {
            Log.i(HelperListener.TAG, "HELPER open: verdict")
            IntakeSeam.presenter.present(this, known.source) { IntakeOutcome.Judged(known) }
        } else {
            Log.i(HelperListener.TAG, "HELPER open: checking in the foreground")
            IntakeSeam.presenter.present(this, IntakeSource.SHARED_TEXT, HelperCheck.work(this, entry.message))
        }
        finish()
    }

    companion object {
        const val EXTRA_ENTRY = "app.clarity.android.helper.ENTRY"
    }
}

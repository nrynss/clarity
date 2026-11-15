package app.clarity.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.lifecycle.lifecycleScope
import app.clarity.android.allowlist.AllowlistActivity
import com.google.firebase.FirebaseApp
import kotlinx.coroutines.launch

/**
 * T5.1's placeholder screen: runs the start-up checks and lists their result lines.
 * T5.4 replaces it with the verdict screen; the checks stay in [BootChecks].
 *
 * The AI Logic probe is not a start-up check: it spends a request, so it runs only when
 * the launch intent carries the `ai_probe` extra, and only in debuggable builds.
 */
class MainActivity : androidx.activity.ComponentActivity() {
    private lateinit var view: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        view = TextView(this).apply { setPadding(32, 48, 32, 48); textSize = 14f }
        val column = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }
        // T5.5's entry point, the smallest wiring hunk: a button beside the checks. T5.4's
        // verdict screen replaces this screen and carries the entry forward.
        column.addView(
            Button(this).apply {
                setText(R.string.allowlist_title)
                setOnClickListener { startActivity(Intent(this@MainActivity, AllowlistActivity::class.java)) }
            },
        )
        column.addView(view)
        setContentView(ScrollView(this).apply { fitsSystemWindows = true; addView(column) })
        val app = FirebaseApp.getApps(this).firstOrNull()
        val probeAi = intent.getBooleanExtra("ai_probe", false) && BuildConfig.DEBUG
        // T5.5's on-device proof (AllowlistActivity is not exported): same pattern as the
        // AI Logic probe, debug builds only.
        if (intent.getBooleanExtra("allowlist_proof", false) && BuildConfig.DEBUG) {
            startActivity(Intent(this, AllowlistActivity::class.java).putExtra("proof", true))
        }

        lifecycleScope.launch {
            show(BootChecks.bridge())
            show(BootChecks.firebaseStatus(app))
            if (app != null) {
                show(BootChecks.appCheck(app))
                show(BootChecks.remoteConfig(app))
                if (probeAi) show(BootChecks.aiLogic(app))
            }
            show("done")
        }
    }

    private fun show(line: String) {
        view.append(line + "\n")
    }
}

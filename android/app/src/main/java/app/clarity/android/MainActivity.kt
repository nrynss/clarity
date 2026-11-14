package app.clarity.android

import android.app.Activity
import android.os.Bundle
import android.widget.ScrollView
import android.widget.TextView
import androidx.lifecycle.lifecycleScope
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
        setContentView(ScrollView(this).apply { addView(view) })
        val app = FirebaseApp.getApps(this).firstOrNull()
        val probeAi = intent.getBooleanExtra("ai_probe", false) && BuildConfig.DEBUG

        lifecycleScope.launch {
            show(BootChecks.bridge())
            show(BootChecks.firebaseStatus(this@MainActivity, app))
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

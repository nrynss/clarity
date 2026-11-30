package app.clarity.android.reminder

import android.app.Activity
import android.widget.TextView
import app.clarity.android.R
import app.clarity.android.model.VerdictModels
import app.clarity.android.verdict.Ui
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/** The on-device model's state, as the home screen says it. */
enum class ModelState { CHECKING, READY, DOWNLOADING, UNAVAILABLE }

/**
 * Reads the start-up `prepare` line (`VerdictModels.prepareStatus`, T5.3e) into one of four
 * states. The app only reports: AICore downloads and updates the model itself. The line's
 * shape is `on-device first=… fast_status=… stable_status=… first_state=… [stable=…]`; the
 * tests pin the shapes the check produces.
 */
object ModelStatus {
    private const val NOT_RUN = "not run"

    fun parse(line: String): ModelState {
        if (line == NOT_RUN || line.contains("skipped")) return ModelState.CHECKING
        if (!line.startsWith("on-device ") || line.startsWith("on-device check failed") || line.contains("no on-device extension")) {
            return ModelState.UNAVAILABLE
        }
        val fields = FIELD.findAll(line).associate { it.groupValues[1] to it.groupValues[2] }
        val firstState = fields["first_state"] ?: return ModelState.UNAVAILABLE
        // The stable model's own state is appended only when Nano 4 Fast was the first try.
        val firstStatus = if (line.contains(" stable=")) fields["fast_status"] else fields["stable_status"]
        return when {
            firstState == "warmed-up" || firstState == "available" || firstState == "download=DownloadCompleted" -> ModelState.READY
            firstStatus?.contains("DOWNLOADING", ignoreCase = true) == true -> ModelState.DOWNLOADING
            firstState.startsWith("download=") && !firstState.contains("Fail", ignoreCase = true) -> ModelState.DOWNLOADING
            else -> ModelState.UNAVAILABLE
        }
    }

    private val FIELD = Regex("""(\w+)=(\S+)""")

    fun label(state: ModelState): Int =
        when (state) {
            ModelState.CHECKING -> R.string.model_status_checking
            ModelState.READY -> R.string.model_status_ready
            ModelState.DOWNLOADING -> R.string.model_status_downloading
            ModelState.UNAVAILABLE -> R.string.model_status_unavailable
        }

    /** The home screen's one line. Build it once; call [start] on resume and [stop] on pause. */
    class Line(private val activity: Activity, private val scope: CoroutineScope) {
        val view: TextView =
            Ui.text(activity, 15f, R.color.clarity_ink_soft).apply {
                id = R.id.home_model_status
                setText(label(ModelState.CHECKING))
            }
        private var job: Job? = null

        fun start() {
            // The home screen asks for the process's one preparation. A run skipped for the
            // background did not spend the latch (issue #51), so this starts it now; a run
            // that already prepared keeps the latch and this is a no-op.
            VerdictModels.prepareInBackground()
            job?.cancel()
            job =
                scope.launch {
                    var retries = 0
                    while (isActive) {
                        val raw = VerdictModels.prepareStatus
                        if (raw.contains("skipped") && retries < RETRIES) {
                            // Ask again through the latch, never around it, so two
                            // preparations cannot run at once and a finished skip releases it.
                            retries++
                            VerdictModels.prepareInBackground()
                        }
                        val state = parse(raw)
                        view.setText(label(state))
                        if (state != ModelState.CHECKING && state != ModelState.DOWNLOADING) break
                        delay(POLL_MILLIS)
                    }
                }
        }

        fun stop() {
            job?.cancel()
        }
    }

    private const val POLL_MILLIS = 2_000L

    /** How many times the home screen re-asks after a skipped run before it stops trying. */
    private const val RETRIES = 3
}

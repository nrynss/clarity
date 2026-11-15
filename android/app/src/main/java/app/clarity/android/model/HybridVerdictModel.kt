package app.clarity.android.model

import android.app.ActivityManager
import android.util.Log
import app.clarity.ffi.verdictJsonSchema
import com.google.firebase.Firebase
import com.google.firebase.FirebaseApp
import com.google.firebase.ai.DownloadStatus
import com.google.firebase.ai.GenerativeModel
import com.google.firebase.ai.InferenceSource
import com.google.firebase.ai.OnDeviceModelStatus
import com.google.firebase.ai.ai
import com.google.firebase.ai.type.GenerativeBackend
import com.google.firebase.ai.type.PublicPreviewAPI
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * The verdict call through Firebase AI Logic hybrid inference: `PREFER_ON_DEVICE` (Gemini Nano
 * where AICore has it, otherwise, or on any on-device failure, the cloud), the Vertex AI
 * (Agent Platform) backend at [ModelConfig.LOCATION], cloud model [ModelConfig.CLOUD_MODEL].
 *
 * It uses `generateContent`, not `generateObject`: on the device `generateObject` returns the
 * decoded object with an empty text part (firebase-ai 18.2.0), and the contract needs the raw
 * answer text in core. The cloud call carries core's schema as structured output; the
 * on-device call relies on the prompt's own answer rules, and core rejects anything else.
 */
@OptIn(PublicPreviewAPI::class)
class HybridVerdictModel(app: FirebaseApp, reserves: ModelConfig.OutputReserves, schemaJson: String) : VerdictModel {
    val model: GenerativeModel =
        Firebase.ai(app, GenerativeBackend.agentPlatform(ModelConfig.LOCATION)).generativeModel(
            modelName = ModelConfig.CLOUD_MODEL,
            generationConfig = ModelConfig.cloudGenerationConfig(reserves, VerdictSchema.fromCore(schemaJson)),
            onDeviceConfig = ModelConfig.onDeviceConfig(reserves),
        )

    override suspend fun ask(prompt: String): ModelReply {
        val response = model.generateContent(prompt)
        val path =
            when (response.inferenceSource) {
                InferenceSource.ON_DEVICE -> AnswerPath.ON_DEVICE
                InferenceSource.IN_CLOUD -> AnswerPath.CLOUD
                else -> AnswerPath.NONE
            }
        val usage = response.usageMetadata?.let { TokenUsage(it.promptTokenCount, it.candidatesTokenCount ?: 0, it.thoughtsTokenCount) }
        return ModelReply(response.text, path, usage)
    }

    /**
     * research/firebase.md section 9 item 8: requests never trigger the on-device model's
     * download, so the app checks it at start-up, downloads it when it is downloadable, and
     * warms it up when it is there. Only in the foreground (AICore refuses background work).
     * Returns a one-line status for the log.
     */
    suspend fun prepare(foreground: Boolean): String {
        if (!foreground) return "skipped (not in the foreground)"
        val device = model.onDeviceExtension ?: return "no on-device extension in this build"
        return when (val status = device.checkStatus()) {
            OnDeviceModelStatus.AVAILABLE -> {
                device.warmUp()
                "status=$status warmed-up"
            }
            OnDeviceModelStatus.DOWNLOADABLE -> {
                var last = "none"
                device.download().collect { last = downloadName(it) }
                if (last == "DownloadCompleted") device.warmUp()
                "status=$status download=$last"
            }
            else -> "status=$status"
        }
    }

    private fun downloadName(s: DownloadStatus): String = s.javaClass.simpleName
}

/**
 * The app's one hybrid model and model stage. The model is built on first use from the
 * default Firebase app; with no Firebase client values in the build there is no model and
 * every routed message keeps its floor.
 */
object VerdictModels {
    const val TAG = "ClarityModel"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @Volatile
    private var hybrid: HybridVerdictModel? = null

    @Volatile
    private var prepareStarted = false

    /** The last start-up preparation's status line, for the probe. */
    @Volatile
    var prepareStatus: String = "not run"
        private set

    val stage: ModelStage = ModelStage({ hybrid() })

    /** The hybrid model for the default Firebase app, or null when Firebase is not configured. */
    fun hybrid(): HybridVerdictModel? {
        hybrid?.let { return it }
        val app =
            try {
                FirebaseApp.getInstance()
            } catch (e: IllegalStateException) {
                return null
            }
        return forApp(app)
    }

    @Synchronized
    fun forApp(app: FirebaseApp): HybridVerdictModel =
        hybrid ?: HybridVerdictModel(app, ModelConfig.OutputReserves.fromCore(), verdictJsonSchema()).also { hybrid = it }

    /** Starts the on-device preparation once per process, off the main thread. */
    fun prepareInBackground() {
        synchronized(this) {
            if (prepareStarted) return
            prepareStarted = true
        }
        scope.launch { prepare() }
    }

    suspend fun prepare(): String {
        val line =
            try {
                hybrid()?.prepare(inForeground())?.let { "on-device $it" } ?: "no model (Firebase not configured)"
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                "on-device check failed: ${e.javaClass.simpleName}"
            }
        prepareStatus = line
        Log.i(TAG, "PREPARE $line")
        return line
    }

    private fun inForeground(): Boolean {
        val info = ActivityManager.RunningAppProcessInfo()
        ActivityManager.getMyMemoryState(info)
        return info.importance <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND
    }
}

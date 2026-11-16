package app.clarity.android.model

import android.app.ActivityManager
import android.util.Log
import app.clarity.ffi.verdictJsonSchema
import com.google.firebase.Firebase
import com.google.firebase.FirebaseApp
import com.google.firebase.ai.DownloadStatus
import com.google.firebase.ai.GenerativeModel
import com.google.firebase.ai.InferenceSource
import com.google.firebase.ai.OnDeviceExtension
import com.google.firebase.ai.OnDeviceModelStatus
import com.google.firebase.ai.ai
import com.google.firebase.ai.type.GenerateContentResponse
import com.google.firebase.ai.type.GenerativeBackend
import com.google.firebase.ai.type.PublicPreviewAPI
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The verdict call through Firebase AI Logic hybrid inference: `PREFER_ON_DEVICE` (Gemini Nano
 * where AICore has it, otherwise, or on any on-device failure, the cloud), the Vertex AI
 * (Agent Platform) backend at [ModelConfig.LOCATION], cloud model [ModelConfig.CLOUD_MODEL].
 *
 * It uses `generateContent` on both paths (T5.3c), and the raw answer text goes to core as it
 * came: the cloud call carries core's schema as structured output; on the device Nano answers
 * the object inside one Markdown json fence, which core accepts (`docs/verdict.md`, "The
 * fence"). On-device structured output is not used: in firebase-ai 18.2.0 `generateObject`
 * returns the decoded object with an empty text part, and the contract needs the raw text.
 */
@OptIn(PublicPreviewAPI::class)
class HybridVerdictModel(
    app: FirebaseApp,
    reserves: ModelConfig.OutputReserves,
    schemaJson: String,
    private val settings: ModelSettings = ModelSettings.RELEASE,
) : VerdictModel {
    val model: GenerativeModel =
        Firebase.ai(app, GenerativeBackend.agentPlatform(ModelConfig.LOCATION)).generativeModel(
            modelName = ModelConfig.CLOUD_MODEL,
            generationConfig = ModelConfig.cloudGenerationConfig(reserves, VerdictSchema.fromCore(schemaJson)),
            onDeviceConfig = ModelConfig.onDeviceConfig(reserves, settings.onDeviceOption),
        )

    override suspend fun ask(prompt: String): ModelReply {
        val response = model.generateContent(prompt)
        return ModelReply(response.text, path(response), usage(response)).also { VerdictModels.tap?.replied(it) }
    }

    private fun path(response: GenerateContentResponse): AnswerPath =
        when (response.inferenceSource) {
            InferenceSource.ON_DEVICE -> AnswerPath.ON_DEVICE
            InferenceSource.IN_CLOUD -> AnswerPath.CLOUD
            else -> AnswerPath.NONE
        }

    private fun usage(response: GenerateContentResponse): TokenUsage? =
        response.usageMetadata?.let { TokenUsage(it.promptTokenCount, it.candidatesTokenCount ?: 0, it.thoughtsTokenCount) }

    /**
     * research/firebase.md section 9 item 8: requests never trigger the on-device model's
     * download, so the app checks it at start-up, downloads it when it is downloadable, and
     * warms it up when it is there. Only in the foreground (AICore refuses background work).
     * Returns a one-line status for the log, which names the option asked for and the base model
     * AICore reports (`getBaseModelName()`, T5.3d), so a run names the model it used.
     */
    suspend fun prepare(foreground: Boolean): String {
        if (!foreground) return "skipped (not in the foreground)"
        val device = model.onDeviceExtension ?: return "no on-device extension in this build"
        val status = device.checkStatus()
        // Logged before the warm-up or download, either of which can take long or, offline,
        // never end: the run still names the option and the model AICore reports.
        val named = "status=$status option=${settings.optionName} timeout_ms=${settings.timeoutMillis} model=${modelName(device)}"
        Log.i(VerdictModels.TAG, "CHECK $named")
        val state = when (status) {
            OnDeviceModelStatus.AVAILABLE -> {
                device.warmUp()
                "warmed-up"
            }
            OnDeviceModelStatus.DOWNLOADABLE -> {
                var last = "none"
                device.download().collect { last = downloadName(it) }
                if (last == "DownloadCompleted") device.warmUp()
                "download=$last"
            }
            else -> "-"
        }
        return "$named $state"
    }

    /**
     * The installed base model's name as AICore reports it (`getBaseModelName()`), `-` when it
     * gives none, `-(<exception>)` when it fails and `-(Timeout)` after [NAME_TIMEOUT_MILLIS].
     */
    private suspend fun modelName(device: OnDeviceExtension): String =
        try {
            withTimeoutOrNull(NAME_TIMEOUT_MILLIS) { device.getModelName() }?.ifBlank { "-" } ?: "-(Timeout)"
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            "-(${e.javaClass.simpleName})"
        }

    private fun downloadName(s: DownloadStatus): String = s.javaClass.simpleName

    private companion object {
        const val NAME_TIMEOUT_MILLIS = 20_000L
    }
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

    /** The debug build's raw-reply capture (`src/debug/`); null in release. */
    @Volatile
    var tap: ReplyTap? = null

    /** The last start-up preparation's status line, for the probe. */
    @Volatile
    var prepareStatus: String = "not run"
        private set

    /**
     * The model stage's timeout and the on-device model option. Release keeps
     * [ModelSettings.RELEASE]; the debug build sets its own from `src/debug/` when the process
     * starts (a content provider, so before the model and the stage below are first built).
     */
    @Volatile
    var settings: ModelSettings = ModelSettings.RELEASE

    /** Built on first use, so it takes [settings]' timeout as the build set it. */
    val stage: ModelStage by lazy { ModelStage({ hybrid() }, settings.timeoutMillis) }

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
        hybrid ?: HybridVerdictModel(app, ModelConfig.OutputReserves.fromCore(), verdictJsonSchema(), settings).also { hybrid = it }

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

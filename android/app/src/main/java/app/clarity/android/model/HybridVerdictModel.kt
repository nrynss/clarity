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
import com.google.firebase.ai.type.GenerateContentResponse
import com.google.firebase.ai.type.GenerateObjectResponse
import com.google.firebase.ai.type.GenerativeBackend
import com.google.firebase.ai.type.JsonSchema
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
 * Where the build registers the on-device verdict shape ([DeviceVerdict.registered]), it calls
 * `generateObject` (T5.3b): on the device ML Kit generates and decodes the object, which is
 * re-serialised to the verdict JSON for core ([AnswerForm.OBJECT]), because Nano's own text
 * wraps the object in a code fence that core rejects; in the cloud the call is the T5.3 one
 * (the same config and schema) and the cloud's raw text goes to core. Otherwise it calls
 * `generateContent`, and the raw text goes to core from either path.
 */
@OptIn(PublicPreviewAPI::class)
class HybridVerdictModel(app: FirebaseApp, reserves: ModelConfig.OutputReserves, schemaJson: String) : VerdictModel {
    val model: GenerativeModel =
        Firebase.ai(app, GenerativeBackend.agentPlatform(ModelConfig.LOCATION)).generativeModel(
            modelName = ModelConfig.CLOUD_MODEL,
            generationConfig = ModelConfig.cloudGenerationConfig(reserves, VerdictSchema.fromCore(schemaJson)),
            onDeviceConfig = ModelConfig.onDeviceConfig(reserves),
        )

    private val objectSchema: JsonSchema<DeviceVerdict_MlKitCompanion>? =
        if (DeviceVerdict.registered) DeviceVerdict.objectSchema(schemaJson) else null

    override suspend fun ask(prompt: String): ModelReply {
        val reply =
            when (val schema = objectSchema) {
                null -> textReply(model.generateContent(prompt))
                else -> objectReply(model.generateObject(schema, prompt))
            }
        return reply.also { VerdictModels.tap?.replied(it) }
    }

    private fun textReply(response: GenerateContentResponse): ModelReply = ModelReply(response.text, path(response), usage(response))

    /**
     * On the device the response has no text, only the decoded object ([AnswerForm.OBJECT]);
     * from the cloud it is the model's own JSON text, as with `generateContent`.
     */
    private fun objectReply(r: GenerateObjectResponse<DeviceVerdict_MlKitCompanion>): ModelReply {
        val path = path(r.response)
        if (path != AnswerPath.ON_DEVICE) return textReply(r.response)
        // getObject reads the decoded instance; with none it would try to decode the (empty) text
        // with a serializer this class does not have, which is no answer.
        val decoded: Any? =
            try {
                r.getObject(0)
            } catch (e: RuntimeException) {
                null
            }
        return ModelReply(DeviceVerdict.answerJson(decoded), path, usage(r.response), AnswerForm.OBJECT)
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

    /** The debug build's raw-reply capture (`src/debug/`); null in release. */
    @Volatile
    var tap: ReplyTap? = null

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

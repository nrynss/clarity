package app.clarity.android.model

import android.app.ActivityManager
import android.util.Log
import app.clarity.ffi.verdictJsonSchema
import com.google.firebase.Firebase
import com.google.firebase.FirebaseApp
import com.google.firebase.ai.DownloadStatus
import com.google.firebase.ai.GenerativeModel
import com.google.firebase.ai.InferenceMode
import com.google.firebase.ai.InferenceSource
import com.google.firebase.ai.OnDeviceExtension
import com.google.firebase.ai.OnDeviceModelOption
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
 * The first on-device model a message is asked of (T5.3e). [FAST] and [FULL] are Nano 4 preview
 * models, which never fall back to the cloud on their own so that a stable retry comes first;
 * [STABLE] is the SDK's stable option (Nano 3 or 2), which does fall back to the cloud.
 */
enum class Tier(val answers: AnsweringModel) {
    FAST(AnsweringModel.NANO_V4_FAST),
    FULL(AnsweringModel.NANO_V4_FULL),
    STABLE(AnsweringModel.NANO_V3),
    ;

    companion object {
        /**
         * `AUTO` (a null [option]): Nano 4 Fast when the phone has it `AVAILABLE`, else the stable
         * model (which is used whatever its own status: the SDK falls back to the cloud when it
         * is not there). A named option is taken as named, for a same-phone comparison.
         */
        @OptIn(PublicPreviewAPI::class)
        fun first(option: OnDeviceModelOption?, fastAvailable: Boolean): Tier =
            when (option) {
                null -> if (fastAvailable) FAST else STABLE
                OnDeviceModelOption.PREVIEW_FAST -> FAST
                OnDeviceModelOption.PREVIEW -> FULL
                else -> STABLE
            }
    }
}

/**
 * The verdict call through Firebase AI Logic hybrid inference, the Vertex AI (Agent Platform)
 * backend at [ModelConfig.LOCATION], cloud model [ModelConfig.CLOUD_MODEL]. It holds two
 * on-device models (T5.3e), chosen per phone at start-up ([prepare]): Nano 4 Fast when the phone
 * has it `AVAILABLE` (`ONLY_ON_DEVICE`, no cloud fallback), else the stable model; and the stable
 * model (`PREFER_ON_DEVICE`: Gemini Nano, or the cloud on any on-device failure) as the retry
 * after a Nano 4 answer is rejected or fails. The cloud is considered only after that.
 *
 * It uses `generateContent` on every path (T5.3c), and the raw answer text goes to core as it
 * came: the cloud call carries core's schema as structured output; on the device Nano answers the
 * object, often inside a Markdown fence, which core accepts (`docs/verdict.md`, "The wrapper").
 * On-device structured output is not used: in firebase-ai 18.2.0 `generateObject` returns the
 * decoded object with an empty text part, and the contract needs the raw text.
 */
@OptIn(PublicPreviewAPI::class)
class HybridVerdictModel(
    private val app: FirebaseApp,
    private val reserves: ModelConfig.OutputReserves,
    private val schemaJson: String,
    private val settings: ModelSettings = ModelSettings.RELEASE,
) : VerdictModel {
    private fun build(option: OnDeviceModelOption, mode: InferenceMode): GenerativeModel =
        Firebase.ai(app, GenerativeBackend.agentPlatform(ModelConfig.LOCATION)).generativeModel(
            modelName = ModelConfig.CLOUD_MODEL,
            generationConfig = ModelConfig.cloudGenerationConfig(reserves, VerdictSchema.fromCore(schemaJson)),
            onDeviceConfig = ModelConfig.onDeviceConfig(reserves, option, mode),
        )

    /** The stable model, with the SDK's cloud fallback: the retry, and the first try without Nano 4. */
    val model: GenerativeModel by lazy { build(OnDeviceModelOption.STABLE, ModelConfig.MODE) }
    private val fast: GenerativeModel by lazy { build(OnDeviceModelOption.PREVIEW_FAST, ModelConfig.FIRST_TRY_MODE) }
    private val full: GenerativeModel by lazy { build(OnDeviceModelOption.PREVIEW, ModelConfig.FIRST_TRY_MODE) }

    @Volatile
    private var first: Tier? = null

    private fun modelOf(tier: Tier): GenerativeModel =
        when (tier) {
            Tier.FAST -> fast
            Tier.FULL -> full
            Tier.STABLE -> model
        }

    override suspend fun hasStableRetry(): Boolean = resolveFirst() != Tier.STABLE

    override suspend fun ask(prompt: String): ModelReply = answer(resolveFirst(), prompt)

    override suspend fun askStable(prompt: String): ModelReply = answer(Tier.STABLE, prompt)

    private suspend fun answer(tier: Tier, prompt: String): ModelReply {
        val response = modelOf(tier).generateContent(prompt)
        val path = path(response)
        val who =
            when (path) {
                AnswerPath.ON_DEVICE -> tier.answers
                AnswerPath.CLOUD -> AnsweringModel.CLOUD
                AnswerPath.NONE -> AnsweringModel.NONE
            }
        return ModelReply(response.text, path, usage(response), who).also { VerdictModels.tap?.replied(it) }
    }

    /** The first try's model, from the phone's start-up check; checked now if none ran yet. */
    private suspend fun resolveFirst(): Tier = first ?: Tier.first(settings.onDeviceOption, fastAvailable()).also { first = it }

    private suspend fun fastAvailable(): Boolean =
        statusOf(fast.onDeviceExtension) == OnDeviceModelStatus.AVAILABLE

    private suspend fun statusOf(device: OnDeviceExtension?): OnDeviceModelStatus? =
        try {
            device?.let { withTimeoutOrNull(NAME_TIMEOUT_MILLIS) { it.checkStatus() } }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            null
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
     * download, so the app checks both on-device models at start-up (Nano 4 Fast and the stable
     * one), picks the first try's model, downloads what is downloadable and warms the first try's
     * model up when it is there. Only in the foreground (AICore refuses background work).
     * Returns a one-line status for the log, which names the first model, both statuses and the
     * base model AICore reports (`getBaseModelName()`, T5.3d), so a run names the models it used.
     */
    suspend fun prepare(foreground: Boolean): String {
        if (!foreground) return "skipped (not in the foreground)"
        val fastExt = fast.onDeviceExtension
        val stableExt = model.onDeviceExtension ?: return "no on-device extension in this build"
        val fastStatus = statusOf(fastExt)
        val stableStatus = statusOf(stableExt)
        val chosen = Tier.first(settings.onDeviceOption, fastStatus == OnDeviceModelStatus.AVAILABLE)
        first = chosen
        VerdictModels.onDevice = OnDeviceCheck.of(fastStatus, stableStatus, fastMissing = fastExt == null)
        // Logged before any warm-up or download, either of which can take long or, offline,
        // never end: the run still names the options, statuses and models AICore reports.
        val fastName = if (fastExt == null) "-" else modelName(fastExt)
        val stableName = modelName(stableExt)
        Log.i(VerdictModels.TAG, "CHECK option=PREVIEW_FAST status=${fastStatus ?: "-"} model=$fastName")
        Log.i(VerdictModels.TAG, "CHECK option=STABLE status=${stableStatus ?: "-"} model=$stableName")
        val named =
            "first=${chosen.answers.logName} setting=${settings.optionName} timeout_ms=${settings.timeoutMillis} " +
                "fast_status=${fastStatus ?: "-"} fast_model=$fastName stable_status=${stableStatus ?: "-"} stable_model=$stableName"
        Log.i(VerdictModels.TAG, "CHECK $named")
        val firstExt = if (chosen == Tier.FAST) fastExt else stableExt
        val firstStatus = if (chosen == Tier.FAST) fastStatus else stableStatus
        val state = prepareOne(firstExt, firstStatus, warm = true)
        val other = if (chosen == Tier.STABLE) "" else " stable=" + prepareOne(stableExt, stableStatus, warm = false)
        return "$named first_state=$state$other"
    }

    private suspend fun prepareOne(device: OnDeviceExtension?, status: OnDeviceModelStatus?, warm: Boolean): String =
        when (status) {
            OnDeviceModelStatus.AVAILABLE ->
                if (warm) {
                    device?.warmUp()
                    "warmed-up"
                } else {
                    "available"
                }
            OnDeviceModelStatus.DOWNLOADABLE -> {
                var last = "none"
                device?.download()?.collect { last = downloadName(it) }
                if (warm && last == "DownloadCompleted") device?.warmUp()
                "download=$last"
            }
            else -> "-"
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

    private val preparation = PrepareOnce()

    /** The debug build's raw-reply capture (`src/debug/`); null in release. */
    @Volatile
    var tap: ReplyTap? = null

    /**
     * What the start-up check found about the on-device models (T5.11), set as soon as the
     * `CHECK` line is logged, before any warm-up or download. Read only, by the waiting screen.
     */
    @Volatile
    var onDevice: OnDeviceCheck = OnDeviceCheck.UNKNOWN
        internal set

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
    val stage: ModelStage by lazy { ModelStage({ hybrid() }, settings.timeoutMillis, prepare = { prepareInBackground() }) }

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

    /**
     * The work one preparation run does: the real check, download and warm-up. The JVM
     * test replaces it to drive a skipped run, because the foreground test cannot be faked
     * there; production never changes it.
     */
    internal var prepareWork: suspend () -> String = { prepare() }

    /** Test-only: start these tests from a fresh process's latch state. */
    internal fun resetPreparationForTest() {
        preparation.reset()
    }

    /**
     * Starts the on-device preparation once per process, off the main thread. A run in the
     * background returns "skipped" and hands the latch back rather than spending the
     * process's one attempt, so the first foreground check, a share, a bubble or the home
     * screen starts it again (issue #51).
     */
    fun prepareInBackground() {
        if (!preparation.claim()) return
        scope.launch {
            var ran = false
            try {
                ran = !prepareWork().contains("skipped")
            } finally {
                preparation.finish(ran)
            }
        }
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

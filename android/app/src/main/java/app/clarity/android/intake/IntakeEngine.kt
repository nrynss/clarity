package app.clarity.android.intake

import android.util.Log
import app.clarity.android.allowlist.PersonalAllowlist
import app.clarity.android.definitions.Definitions
import app.clarity.android.model.FfiMessageCore
import app.clarity.android.model.ModelRecord
import app.clarity.android.model.VerdictModels
import app.clarity.android.model.logLine
import app.clarity.ffi.Allowlist
import app.clarity.ffi.Assessment
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import app.clarity.ffi.assess

/**
 * What the engine said about one message. [text] is the normalised message it judged.
 * [model] is the model stage's record (T5.3): whether the model was asked, which path
 * answered (on device or cloud, or none), the outcome and the token counts.
 */
data class IntakeResult(
    val source: IntakeSource,
    val text: String,
    val floor: Verdict,
    val verdict: Verdict,
    val stage: Stage,
    val reason: Reason,
    val families: List<String>,
    val model: ModelRecord = ModelRecord.NOT_NEEDED,
)

/** The engine behind intake: text in, verdict out. A fake stands in for it in tests. */
fun interface TextEngine {
    /** The deterministic engine alone: a message routed to the model keeps its floor. */
    fun judge(source: IntakeSource, text: String): IntakeResult

    /**
     * The verdict with the model stage: what intake calls. A message the engine routed to
     * the model is asked of the model and finalized by core. Without a model stage (a fake
     * engine) it is [judge].
     */
    suspend fun judgeWithModel(source: IntakeSource, text: String): IntakeResult = judge(source, text)
}

/**
 * The core through the FFI, the same calls [app.clarity.android.CoreBridge] makes (its
 * `probe` is fixed to one synthetic message, so it cannot take a text). The definitions
 * pack is the delivered one ([app.clarity.android.definitions.Definitions.current], T5.6);
 * the allowlist is the personal one ([app.clarity.android.allowlist.PersonalAllowlist], T5.5).
 * Between `assess` and `finalize`, a message
 * routed to the model goes to [VerdictModels.stage] (T5.3), which asks the hybrid model with
 * core's prompt and finalizes the raw answer in core. The safety invariant is applied in the
 * core; nothing here can move a verdict towards REAL.
 */
object CoreTextEngine : TextEngine {
    init {
        // Intake is the app's foreground start-up: check, download or warm up the on-device model.
        VerdictModels.prepareInBackground()
    }

    override fun judge(source: IntakeSource, text: String): IntakeResult =
        withAssessment(text) { assessment -> result(source, text, assessment, assessment.finalize(null), ModelRecord.NOT_NEEDED) }

    override suspend fun judgeWithModel(source: IntakeSource, text: String): IntakeResult {
        // One snapshot of the live pack: the message is assessed, prompted and its answer checked
        // against the same definitions, even if a fetched pack swaps in meanwhile.
        val defs = Definitions.current
        Allowlist.fromJson(PersonalAllowlist.coreJson()).use { allowlist ->
            assess(defs, allowlist, text, null).use { assessment ->
                val decision = VerdictModels.stage.decide(FfiMessageCore(defs, assessment, text))
                val r = result(source, text, assessment, decision.verdict, decision.record)
                Log.i(VerdictModels.TAG, decision.record.logLine(r.stage, r.floor, r.verdict))
                return r
            }
        }
    }

    private inline fun <T> withAssessment(text: String, block: (Assessment) -> T): T =
        Allowlist.fromJson(PersonalAllowlist.coreJson()).use { allowlist -> assess(Definitions.current, allowlist, text, null).use(block) }

    private fun result(source: IntakeSource, text: String, a: Assessment, verdict: Verdict, record: ModelRecord) =
        IntakeResult(
            source = source,
            text = text,
            floor = a.floor(),
            verdict = verdict,
            stage = a.stage(),
            reason = a.reason(),
            families = a.hits().map { it.family },
            model = record,
        )
}

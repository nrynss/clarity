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
import app.clarity.ffi.CompiledDefinitions
import app.clarity.ffi.Reason
import app.clarity.ffi.SenderKey
import app.clarity.ffi.Signals
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import app.clarity.ffi.assess

/**
 * What the engine said about one message. [text] is the normalised message it judged.
 * [model] is the model stage's record (T5.3): whether the model was asked, which path
 * answered (on device or cloud, or none), the outcome and the token counts.
 *
 * T5.4 adds what the verdict screen and the report record need: [sender], the From the user
 * typed (null when none was given; it is a hint the engine reads, never an identity it
 * trusts); [matched], the allowlist entry the sender matched (`Assessment.allowlisted()`),
 * which is what a REAL verdict explains itself with; [signals], what the message asks for; and
 * [definitionsVersion], the version of the pack it was assessed with.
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
    val sender: String? = null,
    val matched: SenderKey? = null,
    val signals: Signals? = null,
    val definitionsVersion: Long = BUNDLED_DEFINITIONS_VERSION,
)

/**
 * What the engine knows the moment it has assessed a message the model still has to check:
 * the floor and its evidence, and nothing that could be read as a final verdict. It has no
 * `verdict` field on purpose. The model can only raise the floor (the safety invariant), so
 * the verdict screen shows this as provisional, never as the answer, while the model runs.
 */
data class Provisional(
    val source: IntakeSource,
    val text: String,
    val floor: Verdict,
    val reason: Reason,
    val families: List<String>,
    val sender: String?,
    val matched: SenderKey?,
)

/** The engine behind intake: text in, verdict out. A fake stands in for it in tests. */
fun interface TextEngine {
    /** The deterministic engine alone: a message routed to the model keeps its floor. */
    fun judge(source: IntakeSource, text: String): IntakeResult

    /**
     * The verdict with the model stage, with no sender. A message the engine routed to the
     * model is asked of the model and finalized by core. Without a model stage (a fake
     * engine) it is [judge].
     */
    suspend fun judgeWithModel(source: IntakeSource, text: String): IntakeResult = judge(source, text)

    /**
     * What intake calls (T5.4): the verdict with the model stage for a message from [sender]
     * (null when none is known), calling [onFloor] once, before the model is asked, when the
     * engine routed the message to the model. A settled message never calls [onFloor]. A fake
     * engine ignores the sender and reports no floor.
     */
    suspend fun check(
        source: IntakeSource,
        text: String,
        sender: String?,
        onFloor: (Provisional) -> Unit,
    ): IntakeResult = judgeWithModel(source, text)
}

/**
 * The definitions version a result carries only when no pack is loaded at all (the bundled
 * pack failed validation and no fetched pack is active): the bundled `res/raw/definitions_v1.json`'s
 * own `version` is 1. When a pack is loaded, the report records that pack's own version instead.
 */
const val BUNDLED_DEFINITIONS_VERSION = 1L

/** The longest From the engine is given: a phone number or a sender header is far shorter. */
const val MAX_SENDER_LENGTH = 64

/** The typed From as the engine gets it: trimmed, capped, and null when blank. */
fun cleanSender(raw: String?): String? = raw?.trim()?.take(MAX_SENDER_LENGTH)?.trim()?.takeIf { it.isNotEmpty() }

/**
 * The core through the FFI, the same calls [app.clarity.android.CoreBridge] makes (its
 * `probe` is fixed to one synthetic message, so it cannot take a text). The definitions
 * pack is the delivered one ([app.clarity.android.definitions.Definitions.current], T5.6);
 * the allowlist is the personal one ([app.clarity.android.allowlist.PersonalAllowlist], T5.5);
 * the sender is the From the user typed, or null (T5.4). Between `assess` and `finalize`, a
 * message routed to the model goes to [VerdictModels.stage] (T5.3), which asks the hybrid
 * model with core's prompt and finalizes the raw answer in core. The safety invariant is
 * applied in the core; nothing here can move a verdict towards REAL.
 */
object CoreTextEngine : TextEngine {
    init {
        // Intake is the app's foreground start-up: check, download or warm up the on-device model.
        VerdictModels.prepareInBackground()
    }

    override fun judge(source: IntakeSource, text: String): IntakeResult =
        withAssessment(text) { defs, assessment ->
            result(source, text, null, assessment, assessment.finalize(null), ModelRecord.NOT_NEEDED, packVersion(defs))
        }

    override suspend fun judgeWithModel(source: IntakeSource, text: String): IntakeResult = check(source, text, null) {}

    override suspend fun check(
        source: IntakeSource,
        text: String,
        sender: String?,
        onFloor: (Provisional) -> Unit,
    ): IntakeResult {
        // One snapshot of the live pack: the message is assessed, prompted and its answer checked
        // against the same definitions, even if a fetched pack swaps in meanwhile.
        val defs = Definitions.current
        val version = packVersion(defs)
        val from = cleanSender(sender)
        Allowlist.fromJson(PersonalAllowlist.coreJson()).use { allowlist ->
            assess(defs, allowlist, text, from).use { assessment ->
                if (assessment.stage() == Stage.NEEDS_MODEL) {
                    onFloor(
                        Provisional(
                            source = source,
                            text = text,
                            floor = assessment.floor(),
                            reason = assessment.reason(),
                            families = assessment.hits().map { it.family },
                            sender = from,
                            matched = assessment.allowlisted(),
                        ),
                    )
                }
                val decision = VerdictModels.stage.decide(FfiMessageCore(defs, assessment, text))
                val r = result(source, text, from, assessment, decision.verdict, decision.record, version)
                Log.i(VerdictModels.TAG, decision.record.logLine(r.stage, r.floor, r.verdict))
                return r
            }
        }
    }

    private inline fun <T> withAssessment(text: String, block: (CompiledDefinitions?, Assessment) -> T): T {
        val defs = Definitions.current
        return Allowlist.fromJson(PersonalAllowlist.coreJson()).use { allowlist ->
            assess(defs, allowlist, text, null).use { assessment -> block(defs, assessment) }
        }
    }

    /** The version the loaded pack declares in its own JSON; the bundled constant only when no pack is loaded. */
    private fun packVersion(defs: CompiledDefinitions?): Long = defs?.version()?.toLong() ?: BUNDLED_DEFINITIONS_VERSION

    private fun result(
        source: IntakeSource,
        text: String,
        sender: String?,
        a: Assessment,
        verdict: Verdict,
        record: ModelRecord,
        version: Long,
    ) = IntakeResult(
        source = source,
        text = text,
        floor = a.floor(),
        verdict = verdict,
        stage = a.stage(),
        reason = a.reason(),
        families = a.hits().map { it.family },
        model = record,
        sender = sender,
        matched = a.allowlisted(),
        signals = a.signals(),
        definitionsVersion = version,
    )
}

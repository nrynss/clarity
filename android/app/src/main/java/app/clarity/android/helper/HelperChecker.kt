package app.clarity.android.helper

import app.clarity.android.intake.ImageTextReader
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakePipeline
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.intake.TextEngine
import app.clarity.android.model.ModelOutcome
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict

/** Why an automatic check stopped at the floor without asking the model. */
enum class Skip(val logName: String) {
    /** The scan found nothing (floor REAL): no warning is due, so no model call is spent on it. */
    NOTHING_FOUND("nothing-found"),

    /** The day's automatic cloud cap was reached. */
    CAP("cap"),
}

/** What one automatic check came to: the warning, and the verdict when the engine reached one. */
data class HelperDecision(
    val warning: Warning,
    /** The full result; null when the model was skipped or the check found no text. */
    val result: IntakeResult?,
    /** The floor and its evidence when the engine routed the message to the model. */
    val provisional: Provisional?,
    /** Why the model was not asked about a message the engine routed to it; null when it was asked or not needed. */
    val skipped: Skip?,
    val cloudCalls: Int,
) {
    val modelSkipped: Boolean
        get() = skipped != null

    /** The scam families named, from the result, or from the floor when the model was skipped. */
    val families: List<String>
        get() = result?.families ?: provisional?.families.orEmpty()

    val stage: Stage?
        get() = result?.stage ?: provisional?.let { Stage.NEEDS_MODEL }

    val floor: Verdict?
        get() = result?.floor ?: provisional?.floor

    val verdict: Verdict?
        get() = result?.verdict
}

/**
 * One automatic check, on the same engine path as a shared message: the message goes through
 * [IntakePipeline.typed] (normalised, the sender cleaned as a typed From) to [TextEngine.check],
 * so the allowlist, the safety invariant and the verdict contract apply unchanged. The source is
 * [IntakeSource.SHARED_TEXT]: the message arrived from another app, as a share does.
 *
 * The scan runs at once. A message the engine routes to the model is asked of the model only
 * when [cap] allows one more automatic cloud-capable check today; otherwise the check stops at
 * the floor, before any model call, and the floor decides the warning ([WarningRule.skipped]).
 */
class HelperChecker(engine: TextEngine, private val cap: CloudCap) {
    private val pipeline = IntakePipeline(NoImages, engine)

    /**
     * Checks [message]. First the scan alone: the check stops at the floor, before any model
     * call. A settled message is decided there. A message routed to the model whose floor is
     * REAL (the scan found nothing, or a trusted sender's message asking for nothing) gets no
     * warning whatever the model says that is not FAKE or ASK, so no automatic call is spent on
     * it: "REAL or nothing found: no notification". Otherwise the message is checked again in
     * full (the scan is deterministic and takes milliseconds) when [cap] allows one more
     * automatic check today; [beforeModel] runs just before that, so the listener can put the
     * app in a state the model can run in. Past the cap, the floor decides the warning.
     */
    suspend fun check(message: Incoming, beforeModel: suspend () -> Unit = {}): HelperDecision {
        var floor: Provisional? = null
        val scanned =
            try {
                pipeline.typed(IntakeSource.SHARED_TEXT, message.text, message.sender) { p ->
                    floor = p
                    throw ModelSkipped()
                }
            } catch (e: ModelSkipped) {
                null
            }
        if (scanned != null) return decided(scanned, null)
        val p = floor ?: return HelperDecision(Warning.NONE, null, null, skipped = null, cloudCalls = 0)
        if (p.floor == Verdict.REAL) return HelperDecision(Warning.NONE, null, p, Skip.NOTHING_FOUND, cloudCalls = 0)
        if (!cap.allowed()) return HelperDecision(WarningRule.skipped(p.floor), null, p, Skip.CAP, cloudCalls = 0)
        beforeModel()
        val full = pipeline.typed(IntakeSource.SHARED_TEXT, message.text, message.sender)
        return decided(full, p)
    }

    private fun decided(outcome: IntakeOutcome, floor: Provisional?): HelperDecision {
        if (outcome !is IntakeOutcome.Judged) return HelperDecision(Warning.NONE, null, floor, skipped = null, cloudCalls = 0)
        val r = outcome.result
        val calls = CloudCap.cloudCalls(r.model)
        cap.record(calls)
        val warning = WarningRule.of(r.stage, r.floor, r.verdict, r.model.outcome)
        return HelperDecision(warning, r, floor, skipped = null, cloudCalls = calls)
    }

    /** Thrown from the floor callback to stop the check before the model is asked; never escapes [check]. */
    private class ModelSkipped : RuntimeException() {
        override fun fillInStackTrace(): Throwable = this
    }

    /** A notification carries text only; no image is ever read. */
    private object NoImages : ImageTextReader {
        override suspend fun read(uri: String): String = throw UnsupportedOperationException("the helper reads no images")
    }

    companion object {
        /** Whether a decision's model stage ran and answered on this phone (for the log only). */
        fun answeredBy(d: HelperDecision): String =
            when {
                d.skipped != null -> "skipped-${d.skipped.logName}"
                d.result == null -> "-"
                d.result.model.outcome == ModelOutcome.NOT_NEEDED -> "scan"
                else -> d.result.model.path.name.lowercase()
            }
    }
}

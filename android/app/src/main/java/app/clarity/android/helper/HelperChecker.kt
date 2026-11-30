package app.clarity.android.helper

import app.clarity.android.intake.ImageTextReader
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakePipeline
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.intake.TextEngine
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict

/** What the automatic scan of one message came to. */
data class HelperDecision(
    val warning: Warning,
    /** The settled result (the scan decided it); null when the message needs the model or had no text. */
    val result: IntakeResult?,
    /** The floor and its evidence when the engine routed the message to the model. */
    val provisional: Provisional?,
) {
    /** The scam families the scan named. */
    val families: List<String>
        get() = result?.families ?: provisional?.families.orEmpty()

    val stage: Stage?
        get() = result?.stage ?: provisional?.let { Stage.NEEDS_MODEL }

    val floor: Verdict?
        get() = result?.floor ?: provisional?.floor

    /** The engine's reason (for example `ALLOWLISTED`), for the log only. */
    val reason: Reason?
        get() = result?.reason ?: provisional?.reason
}

/**
 * The helper's automatic check: the scan alone, on the same engine path as a shared message.
 * The message goes through [IntakePipeline.typed] (normalised, the engine identity cleaned as a
 * typed From) to [TextEngine.check], so the allowlist, the safety invariant and the verdict contract
 * apply unchanged; the source is [IntakeSource.SHARED_TEXT], as for a share. The check stops at
 * the floor, before any model call: the helper never asks the model on its own. A message the
 * engine routes to the model is offered to the user ([WarningRule]), and the model runs only
 * when the user asks, in the foreground ([HelperCheck]).
 */
class HelperChecker(engine: TextEngine) {
    private val pipeline = IntakePipeline(NoImages, engine)

    suspend fun scan(message: Incoming, bubblesOn: Boolean): HelperDecision {
        var floor: Provisional? = null
        val outcome =
            try {
                pipeline.typed(IntakeSource.SHARED_TEXT, message.text, message.sender) { p ->
                    floor = p
                    throw StopBeforeModel()
                }
            } catch (e: StopBeforeModel) {
                null
            }
        if (outcome is IntakeOutcome.Judged) {
            val r = outcome.result
            return HelperDecision(WarningRule.of(r.stage, r.floor, bubblesOn), r, null)
        }
        val p = floor ?: return HelperDecision(Warning.NONE, null, null)
        return HelperDecision(WarningRule.of(Stage.NEEDS_MODEL, p.floor, bubblesOn), null, p)
    }

    /** Thrown from the floor callback to stop the check before the model is asked; never escapes [scan]. */
    private class StopBeforeModel : RuntimeException() {
        override fun fillInStackTrace(): Throwable = this
    }

    /** A notification carries text only; no image is ever read. */
    internal object NoImages : ImageTextReader {
        override suspend fun read(uri: String): String = throw UnsupportedOperationException("the helper reads no images")
    }
}

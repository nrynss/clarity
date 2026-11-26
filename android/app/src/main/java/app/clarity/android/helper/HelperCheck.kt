package app.clarity.android.helper

import android.content.Context
import app.clarity.android.intake.CoreTextEngine
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakePipeline
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.intake.TextEngine
import app.clarity.android.model.CloudCallMeter
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.withContext

/**
 * The check the user starts from the helper (expanding the bubble, or tapping "Tap to check"):
 * the full intake path with the model, as a pasted message with its From, run by the app's
 * `VerdictSession` in the foreground, where the on-device model and the network are allowed. Its
 * cloud-capable calls count against the daily [CloudCap].
 *
 * T5.10: a check stopped part-way (its screen left the foreground, or another check replaced
 * it) counts the cloud-capable call it had in flight once ([CloudCallMeter]); the re-run is a
 * new run of this work and counts its own calls, so no call is counted twice.
 */
object HelperCheck {
    fun work(context: Context, message: Incoming): suspend ((Provisional) -> Unit) -> IntakeOutcome {
        val app = context.applicationContext
        return work(CoreTextEngine, message) { HelperSettings.of(app).cap() }
    }

    /** The same work on [engine], counting against [cap] (tests use fakes for both). */
    fun work(engine: TextEngine, message: Incoming, cap: () -> CloudCap): suspend ((Provisional) -> Unit) -> IntakeOutcome =
        { onFloor ->
            val meter = CloudCallMeter()
            val outcome =
                try {
                    withContext(meter) {
                        IntakePipeline(HelperChecker.NoImages, engine).typed(IntakeSource.SHARED_TEXT, message.text, message.sender, onFloor)
                    }
                } catch (e: CancellationException) {
                    cap().record(meter.unanswered())
                    throw e
                }
            if (outcome is IntakeOutcome.Judged) cap().record(CloudCap.cloudCalls(outcome.result.model))
            outcome
        }
}

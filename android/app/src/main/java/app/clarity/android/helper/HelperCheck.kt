package app.clarity.android.helper

import android.content.Context
import app.clarity.android.intake.CoreTextEngine
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakePipeline
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional

/**
 * The check the user starts from the helper (expanding the bubble, or tapping "Tap to check"):
 * the full intake path with the model, as a pasted message with its From, run by the app's
 * `VerdictSession` in the foreground, where the on-device model and the network are allowed. Its
 * cloud-capable calls count against the daily [CloudCap].
 */
object HelperCheck {
    fun work(context: Context, message: Incoming): suspend ((Provisional) -> Unit) -> IntakeOutcome {
        val app = context.applicationContext
        return { onFloor ->
            val outcome =
                IntakePipeline(HelperChecker.NoImages, CoreTextEngine).typed(IntakeSource.SHARED_TEXT, message.text, message.sender, onFloor)
            if (outcome is IntakeOutcome.Judged) HelperSettings.of(app).cap().record(CloudCap.cloudCalls(outcome.result.model))
            outcome
        }
    }
}

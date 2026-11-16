package app.clarity.android.intake

import android.app.Activity
import app.clarity.android.verdict.VerdictSession

/**
 * The seam between intake and the verdict screen (T5.2's, reshaped by T5.4 for the wait).
 * Every intake path hands its check to [IntakeSeam.presenter]: [work] reads and judges the
 * message and calls its argument with the engine's floor when the model still has to check
 * it, and the presenter shows the wait and then the verdict. Nothing else in intake knows
 * how a result is shown.
 */
fun interface IntakeResultPresenter {
    fun present(host: Activity, source: IntakeSource, work: suspend ((Provisional) -> Unit) -> IntakeOutcome)
}

object IntakeSeam {
    /** The verdict screen (T5.4). */
    @Volatile
    var presenter: IntakeResultPresenter = VerdictSession
}

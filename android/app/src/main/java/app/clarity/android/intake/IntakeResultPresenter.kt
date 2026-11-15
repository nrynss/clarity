package app.clarity.android.intake

import android.app.Activity
import android.widget.TextView
import app.clarity.android.R

/**
 * THE SEAM FOR T5.4. Every intake path ends in one call to [IntakeSeam.presenter]. T5.4
 * sets it to its verdict screen (or replaces [PlainResultPresenter]); nothing else in
 * intake knows how a result is shown.
 */
fun interface IntakeResultPresenter {
    fun present(host: Activity, result: IntakeResult)
}

object IntakeSeam {
    @Volatile
    var presenter: IntakeResultPresenter = PlainResultPresenter
}

/** The minimal screen: the verdict and why, in the intake activity's result view. */
object PlainResultPresenter : IntakeResultPresenter {
    override fun present(host: Activity, result: IntakeResult) {
        val families = if (result.families.isEmpty()) "none" else result.families.joinToString()
        host.findViewById<TextView>(R.id.intake_result)?.text =
            host.getString(
                R.string.intake_result_format,
                result.verdict.name,
                result.stage.name,
                result.reason.name,
                families,
            )
    }
}

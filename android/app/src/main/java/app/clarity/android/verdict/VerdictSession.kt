package app.clarity.android.verdict

import android.app.Activity
import android.content.Intent
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeResultPresenter
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/** Where one check is. Each carries its run number, so a late update from an older check is ignored. */
sealed interface VerdictState {
    data object Idle : VerdictState

    /** The message is being read (OCR for a screenshot) and assessed; nothing is known yet. */
    data class Reading(val run: Long, val source: IntakeSource) : VerdictState

    /** The engine has its floor and the model is checking the message: the floor is provisional. */
    data class Checking(val run: Long, val provisional: Provisional, val sinceMillis: Long) : VerdictState

    /** The final verdict, as core returned it. */
    data class Done(val run: Long, val result: IntakeResult) : VerdictState

    /** Nothing to judge: no text, an unsupported share, an unreadable image. */
    data class Problem(val run: Long, val outcome: IntakeOutcome) : VerdictState
}

/**
 * Runs one check at a time outside any activity, so a check survives the screen being rotated,
 * covered or reopened, and publishes its [state]: [VerdictState.Reading], then
 * [VerdictState.Checking] the moment the engine has a floor the model still has to check, then
 * [VerdictState.Done] (or [VerdictState.Problem]). A new check cancels the one before.
 */
class VerdictRunner(
    private val scope: CoroutineScope,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    private val mutable = MutableStateFlow<VerdictState>(VerdictState.Idle)
    val state: StateFlow<VerdictState> = mutable.asStateFlow()

    private var run = 0L
    private var job: Job? = null
    private val reported = mutableSetOf<Long>()

    /** Starts a check; [work] does it and calls its argument with the floor when there is one. Returns the run number. */
    @Synchronized
    fun start(source: IntakeSource, work: suspend ((Provisional) -> Unit) -> IntakeOutcome): Long {
        job?.cancel()
        val id = ++run
        mutable.value = VerdictState.Reading(id, source)
        job =
            scope.launch {
                val outcome =
                    try {
                        work { provisional -> publish(id, VerdictState.Checking(id, provisional, clock())) }
                    } catch (e: CancellationException) {
                        throw e
                    } catch (e: Exception) {
                        IntakeOutcome.Failed(e.javaClass.simpleName)
                    }
                publish(
                    id,
                    if (outcome is IntakeOutcome.Judged) VerdictState.Done(id, outcome.result) else VerdictState.Problem(id, outcome),
                )
            }
        return id
    }

    /** Waits for the current check (tests). */
    suspend fun join() {
        val j = synchronized(this) { job }
        j?.join()
    }

    /** Remembers that the run's verdict was reported, so the screen does not offer it twice. */
    @Synchronized
    fun markReported(id: Long) {
        reported += id
    }

    @Synchronized
    fun wasReported(id: Long): Boolean = id in reported

    @Synchronized
    private fun publish(id: Long, next: VerdictState) {
        if (id == run) mutable.value = next
    }
}

/** The app's runner and the intake seam's presenter: start the check, open the verdict screen. */
object VerdictSession : IntakeResultPresenter {
    val runner = VerdictRunner(CoroutineScope(SupervisorJob() + Dispatchers.Default))

    override fun present(host: Activity, source: IntakeSource, work: suspend ((Provisional) -> Unit) -> IntakeOutcome) {
        runner.start(source, work)
        host.startActivity(Intent(host, VerdictActivity::class.java))
    }
}

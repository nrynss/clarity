package app.clarity.android.verdict

import android.app.Activity
import android.content.Intent
import android.util.Log
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeResultPresenter
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.model.CallGuard
import app.clarity.android.model.ModelInterrupted
import app.clarity.android.report.ReportRecord
import app.clarity.android.submit.SubmissionResult
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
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

private enum class SubmissionRunState { IDLE, SENDING, SENT, QUEUED }

/**
 * Runs one check at a time outside any activity, so a check survives the screen being rotated,
 * covered or reopened, and publishes its [state]: [VerdictState.Reading], then
 * [VerdictState.Checking] the moment the engine has a floor the model still has to check, then
 * [VerdictState.Done] (or [VerdictState.Problem]). A new check cancels the one before.
 *
 * T5.10: the screens that show a check (the verdict screen, the helper's bubble) say when they
 * are [shown] and [hidden]. When the last one leaves the foreground (not for a rotation) the
 * check is "away": a check that is [VerdictState.Checking] has its model call cancelled, and a
 * check still reading may finish only if it needs no model (the signature scan's answer stands
 * as it is), since the model stage refuses to call while away ([CallGuard], [ModelInterrupted]).
 * When a screen is back, an interrupted check is run again from the start, under the same run
 * number, so the screen shows "Checking…" again, never a stale timeout.
 */
class VerdictRunner(
    private val scope: CoroutineScope,
    private val clock: () -> Long = System::currentTimeMillis,
    private val log: (String) -> Unit = {},
) {
    private val mutable = MutableStateFlow<VerdictState>(VerdictState.Idle)
    val state: StateFlow<VerdictState> = mutable.asStateFlow()

    private var run = 0L

    /** Which launch of the current run is live: a re-run is the same run, a new launch. */
    private var launch = 0L
    private var job: Job? = null
    private var submissionDocumentId: String? = null
    private var submissionState = SubmissionRunState.IDLE
    private var source: IntakeSource = IntakeSource.PASTE
    private var work: (suspend ((Provisional) -> Unit) -> IntakeOutcome)? = null
    private val reported = mutableSetOf<Long>()

    /** Screens showing a check that are started. */
    private var shown = 0

    /** No screen showing a check is in the foreground since the last one left. */
    private var away = false

    /** How many times the last screen left the foreground. */
    private var leaves = 0L

    /** The current run was stopped by the app leaving the foreground and waits for a screen. */
    private var interrupted = false

    /** Starts a check; [work] does it and calls its argument with the floor when there is one. Returns the run number. */
    @Synchronized
    fun start(source: IntakeSource, work: suspend ((Provisional) -> Unit) -> IntakeOutcome): Long {
        job?.cancel()
        val id = ++run
        this.source = source
        this.work = work
        submissionDocumentId = null
        submissionState = SubmissionRunState.IDLE
        // A check is started from a screen in the foreground.
        away = false
        interrupted = false
        launch(id)
        return id
    }

    /** Runs the current check's work from the start, as launch [launch] of run [id]. Holds the lock. */
    private fun launch(id: Long) {
        val w = work ?: return
        val n = ++launch
        mutable.value = VerdictState.Reading(id, source)
        job =
            scope.launch(Guard(n)) {
                val outcome =
                    try {
                        w { provisional -> publish(id, n, VerdictState.Checking(id, provisional, clock())) }
                    } catch (e: ModelInterrupted) {
                        interruptedBy(n, e.why)
                        return@launch
                    } catch (e: CancellationException) {
                        // Real cancellation of this launch still propagates. A foreign
                        // cancellation must publish a final Problem, never leave Checking.
                        currentCoroutineContext().ensureActive()
                        IntakeOutcome.Failed(e.javaClass.simpleName)
                    } catch (e: Exception) {
                        IntakeOutcome.Failed(e.javaClass.simpleName)
                    }
                publish(
                    id,
                    n,
                    if (outcome is IntakeOutcome.Judged) VerdictState.Done(id, outcome.result) else VerdictState.Problem(id, outcome),
                )
            }
    }

    /** A screen showing a check is started (its `onStart`). */
    @Synchronized
    fun shown() {
        shown++
        if (!away) return
        away = false
        if (interrupted) {
            interrupted = false
            val current = mutable.value
            val waiting = current is VerdictState.Reading || current is VerdictState.Checking
            if (waiting && runOf(current) == run) {
                log("VERDICT run=$run rerun reason=returned")
                launch(run)
            }
        }
    }

    /**
     * A screen showing a check is stopped (its `onStop`). [changing] is a rotation or another
     * configuration change, which recreates the screen at once and is not leaving.
     */
    @Synchronized
    fun hidden(changing: Boolean = false) {
        if (shown > 0) shown--
        if (shown > 0 || changing) return
        away = true
        leaves++
        val s = mutable.value
        if (s is VerdictState.Checking && s.run == run && job?.isActive == true) {
            job?.cancel()
            interrupted = true
            log("VERDICT run=$run paused reason=background model_call=cancelled")
        }
    }

    /** The model stage of launch [n] stopped because the app was away ([ModelInterrupted]). */
    @Synchronized
    private fun interruptedBy(n: Long, why: String) {
        if (n != launch) return
        if (away) {
            interrupted = true
            log("VERDICT run=$run paused reason=$why")
        } else {
            // Back already (a frozen call's timeout fired as the app thawed): run it again now.
            log("VERDICT run=$run rerun reason=$why")
            launch(run)
        }
    }

    /** The check's [CallGuard]: calls are allowed while launch [n] is live and a screen is in the foreground. */
    private inner class Guard(private val n: Long) : CallGuard() {
        override fun mayCall(): Boolean = synchronized(this@VerdictRunner) { n == launch && !away }

        override fun leaves(): Long = synchronized(this@VerdictRunner) { leaves }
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

    /** One random document id for every consent opening of the current check, including re-runs. */
    @Synchronized
    fun submissionId(id: Long): String? {
        if (id != run) return null
        return submissionDocumentId ?: ReportRecord.newId().also { submissionDocumentId = it }
    }

    /** Claims the current run's one write slot; concurrent repeats cannot start another write. */
    @Synchronized
    fun tryBeginSubmission(id: Long): Boolean {
        if (id != run || submissionState != SubmissionRunState.IDLE) return false
        submissionState = SubmissionRunState.SENDING
        return true
    }

    @Synchronized
    fun submissionWasSent(id: Long): Boolean = id == run && submissionState == SubmissionRunState.SENT

    /** The terminal result remembered for this run; null when a write may be attempted. */
    @Synchronized
    fun rememberedSubmissionResult(id: Long): SubmissionResult? =
        if (id != run) {
            null
        } else {
            when (submissionState) {
                SubmissionRunState.SENT -> SubmissionResult.ALREADY_SENT
                SubmissionRunState.QUEUED -> SubmissionResult.QUEUED
                SubmissionRunState.IDLE, SubmissionRunState.SENDING -> null
            }
        }

    /** A sent or queued write is remembered for this run; failure releases the slot for retry. */
    @Synchronized
    fun finishSubmission(id: Long, result: SubmissionResult?) {
        if (id != run) return
        submissionState =
            when (result) {
                SubmissionResult.SENT -> SubmissionRunState.SENT
                SubmissionResult.QUEUED -> SubmissionRunState.QUEUED
                else -> SubmissionRunState.IDLE
            }
    }

    private fun runOf(state: VerdictState): Long =
        when (state) {
            VerdictState.Idle -> 0
            is VerdictState.Reading -> state.run
            is VerdictState.Checking -> state.run
            is VerdictState.Done -> state.run
            is VerdictState.Problem -> state.run
        }

    @Synchronized
    private fun publish(id: Long, n: Long, next: VerdictState) {
        if (id == run && n == launch) {
            mutable.value = next
            if (next is VerdictState.Done || next is VerdictState.Problem) interrupted = false
        }
    }
}

/** The app's runner and the intake seam's presenter: start the check, open the verdict screen. */
object VerdictSession : IntakeResultPresenter {
    val runner = VerdictRunner(CoroutineScope(SupervisorJob() + Dispatchers.Default), log = { Log.i("ClarityVerdict", it) })

    override fun present(host: Activity, source: IntakeSource, work: suspend ((Provisional) -> Unit) -> IntakeOutcome) {
        runner.start(source, work)
        host.startActivity(Intent(host, VerdictActivity::class.java))
    }
}

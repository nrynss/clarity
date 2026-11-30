package app.clarity.android.verdict

import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.report.ReportChannel
import app.clarity.android.report.ReportRecord
import app.clarity.android.submit.ConsentContent
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class VerdictRunnerTest {
    private fun runner() = VerdictRunner(CoroutineScope(SupervisorJob() + Dispatchers.Default), clock = { 42 })

    private val floor = Provisional(IntakeSource.PASTE, "a message", Verdict.REAL, Reason.BENIGN, emptyList(), null, null)
    private val final = IntakeResult(IntakeSource.PASTE, "a message", Verdict.REAL, Verdict.ASK, Stage.NEEDS_MODEL, Reason.BENIGN, emptyList())

    private suspend fun VerdictRunner.await(predicate: (VerdictState) -> Boolean): VerdictState =
        withTimeout(5_000) {
            var s = state.value
            while (!predicate(s)) {
                kotlinx.coroutines.delay(5)
                s = state.value
            }
            s
        }

    @Test
    fun theFloorIsShownWhileTheModelRunsThenReplacedByTheVerdict() =
        runBlocking {
            val r = runner()
            val modelAnswered = CompletableDeferred<Unit>()
            val run =
                r.start(IntakeSource.PASTE) { onFloor ->
                    onFloor(floor)
                    modelAnswered.await()
                    IntakeOutcome.Judged(final)
                }
            val checking = r.await { it is VerdictState.Checking } as VerdictState.Checking
            assertEquals(run, checking.run)
            assertEquals(floor, checking.provisional)
            assertEquals(42L, checking.sinceMillis)
            // Still checking: no verdict has been published while the model runs.
            assertTrue(r.state.value is VerdictState.Checking)
            modelAnswered.complete(Unit)
            r.join()
            assertEquals(VerdictState.Done(run, final), r.state.value)
        }

    @Test
    fun aSettledMessageGoesStraightToTheVerdict() =
        runBlocking {
            val r = runner()
            val seen = mutableListOf<String>()
            val run = r.start(IntakeSource.SHARED_TEXT) { IntakeOutcome.Judged(final) }
            seen += r.state.value.javaClass.simpleName
            r.join()
            assertEquals(VerdictState.Done(run, final), r.state.value)
            assertTrue(seen.single() == "Reading" || seen.single() == "Done")
        }

    @Test
    fun aNewCheckReplacesTheOldOneAndItsLateUpdatesAreIgnored() =
        runBlocking {
            val r = runner()
            val release = CompletableDeferred<Unit>()
            r.start(IntakeSource.PASTE) { onFloor ->
                release.await()
                onFloor(floor)
                IntakeOutcome.Judged(final)
            }
            val second = r.start(IntakeSource.DEBRIEF) { IntakeOutcome.NoText }
            r.join()
            release.complete(Unit)
            assertEquals(VerdictState.Problem(second, IntakeOutcome.NoText), r.state.value)
        }

    @Test
    fun aFailureIsAProblemNotACrash() =
        runBlocking {
            val r = runner()
            val run = r.start(IntakeSource.PASTE) { throw IllegalStateException("boom") }
            r.join()
            assertEquals(VerdictState.Problem(run, IntakeOutcome.Failed("IllegalStateException")), r.state.value)
        }

    @Test
    fun aForeignCancellationPublishesAProblemInsteadOfLeavingChecking() =
        runBlocking {
            val r = runner()
            val run =
                r.start(IntakeSource.PASTE) { onFloor ->
                    onFloor(floor)
                    throw CancellationException("cancelled inside the work")
                }
            r.join()
            assertEquals(VerdictState.Problem(run, IntakeOutcome.Failed("CancellationException")), r.state.value)
        }

    @Test
    fun repeatedConsentForOneRunUsesTheSameDocumentId() =
        runBlocking {
            val r = runner()
            val run = r.start(IntakeSource.PASTE) { IntakeOutcome.Judged(final) }
            r.join()
            fun consent(): ConsentContent {
                val id = requireNotNull(r.submissionId(run))
                val record = ReportRecord.create(final, ReportChannel.SMS, { it }, id = id)
                return requireNotNull(ConsentContent.from(requireNotNull(record)))
            }
            val first = consent()
            val second = consent()
            assertEquals(first.documentId, second.documentId)
            assertTrue(ReportRecord.validId(first.documentId))
            val next = r.start(IntakeSource.PASTE) { IntakeOutcome.NoText }
            r.join()
            assertNotEquals(first.documentId, r.submissionId(next))
        }

    @Test
    fun aReportedRunIsRemembered() {
        val r = runner()
        assertFalse(r.wasReported(1))
        r.markReported(1)
        assertTrue(r.wasReported(1))
        assertFalse(r.wasReported(2))
    }
}

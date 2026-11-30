package app.clarity.android.verdict

import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.MessageCore
import app.clarity.android.model.ModelInterrupted
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.ModelReply
import app.clarity.android.model.ModelStage
import app.clarity.android.model.VerdictModel
import app.clarity.ffi.Finalized
import app.clarity.ffi.Lang
import app.clarity.ffi.ModelVerdict
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * T5.10, the verdict screen's side: a check whose screen leaves the foreground mid-model call
 * has that call cancelled, makes no new call while away, and runs again from the start when the
 * screen is back, under the same run number, to a verdict. A real [ModelStage] with a fake model
 * and a fake core (the JVM cannot load the core library).
 */
class VerdictRunnerBackgroundTest {
    private val answer = """{"verdict":"FAKE","family":"none","reason":"Asks for an OTP.","lang":"en"}"""
    private val floor = Provisional(IntakeSource.PASTE, "a message", Verdict.ASK, Reason.RISK_SIGNALS, emptyList(), null, null)

    private class Core : MessageCore {
        override val stage = Stage.NEEDS_MODEL

        override fun cloudPrompt() = "PROMPT"

        override fun finalize(raw: String?): Finalized =
            if (raw == null) Finalized(Verdict.ASK, null, null) else Finalized(Verdict.FAKE, ModelVerdict(Verdict.FAKE, null, "r", Lang.EN), null)
    }

    /** A model whose every call is decided by [reply], given the call's number (from 1). */
    private class Model(val reply: suspend (Int) -> ModelReply) : VerdictModel {
        val calls = AtomicInteger()
        val cancelled = AtomicInteger()

        override suspend fun ask(prompt: String): ModelReply {
            val n = calls.incrementAndGet()
            try {
                return reply(n)
            } catch (e: kotlin.coroutines.cancellation.CancellationException) {
                cancelled.incrementAndGet()
                throw e
            }
        }
    }

    private val logs = mutableListOf<String>()

    private fun runner() = VerdictRunner(CoroutineScope(SupervisorJob() + Dispatchers.Default), clock = System::currentTimeMillis, log = { synchronized(logs) { logs += it } })

    /** The work an intake path gives the runner: floor, then the model stage, then core's verdict. */
    private fun work(stage: ModelStage, works: AtomicInteger = AtomicInteger(), beforeFloor: suspend () -> Unit = {}): suspend ((Provisional) -> Unit) -> IntakeOutcome =
        { onFloor ->
            works.incrementAndGet()
            beforeFloor()
            onFloor(floor)
            val d = stage.decide(Core())
            IntakeOutcome.Judged(IntakeResult(IntakeSource.PASTE, "a message", Verdict.ASK, d.verdict, Stage.NEEDS_MODEL, Reason.RISK_SIGNALS, emptyList(), d.record))
        }

    private suspend fun VerdictRunner.await(predicate: (VerdictState) -> Boolean): VerdictState =
        withTimeout(5_000) {
            var s = state.value
            while (!predicate(s)) {
                delay(5)
                s = state.value
            }
            s
        }

    private suspend fun until(condition: () -> Boolean) =
        withTimeout(5_000) {
            while (!condition()) delay(5)
        }

    private fun device(text: String?) = ModelReply(text, AnswerPath.ON_DEVICE, null)

    @Test
    fun leavingMidModelCallCancelsItAndReturningRunsTheCheckAgainToAVerdict() =
        runBlocking {
            val model = Model { n -> if (n == 1) awaitCancellation() else device(answer) }
            val r = runner()
            val run = r.start(IntakeSource.PASTE, work(ModelStage({ model }, 10_000)))
            r.shown()
            val first = r.await { it is VerdictState.Checking } as VerdictState.Checking
            until { model.calls.get() == 1 }

            r.hidden() // HOME during CHECKING
            until { model.cancelled.get() == 1 }
            // Away: no new call, no verdict, no Timeout, and the screen still says checking.
            delay(200)
            assertEquals(1, model.calls.get())
            assertTrue(r.state.value is VerdictState.Checking)

            r.shown() // back
            val again = r.await { it is VerdictState.Done } as VerdictState.Done
            assertEquals(run, again.run) // the same check, so the screen and the bubble keep it
            assertEquals(Verdict.FAKE, again.result.verdict)
            assertEquals(ModelOutcome.ACCEPTED, again.result.model.outcome)
            assertEquals(null, again.result.model.failure)
            assertEquals(2, model.calls.get())
            assertEquals(run, first.run)
            assertTrue(logs.any { it.startsWith("VERDICT run=$run paused reason=background") })
            assertTrue(logs.any { it.startsWith("VERDICT run=$run rerun reason=returned") })
        }

    @Test
    fun theRerunShowsCheckingAgainFromTheStart() =
        runBlocking {
            val second = CompletableDeferred<Unit>()
            val model = Model { n ->
                if (n == 1) awaitCancellation()
                second.await()
                device(answer)
            }
            val r = runner()
            val run = r.start(IntakeSource.PASTE, work(ModelStage({ model }, 10_000)))
            r.shown()
            val before = r.await { it is VerdictState.Checking } as VerdictState.Checking
            until { model.calls.get() == 1 }
            r.hidden()
            until { model.cancelled.get() == 1 }
            delay(20)
            r.shown()
            until { model.calls.get() == 2 }
            val now = r.state.value as VerdictState.Checking
            assertEquals(run, now.run)
            assertTrue(now.sinceMillis >= before.sinceMillis + 20) // the wait is timed from the re-run
            second.complete(Unit)
            r.join()
            assertTrue(r.state.value is VerdictState.Done)
        }

    @Test
    fun aRotationIsNotLeaving() =
        runBlocking {
            val release = CompletableDeferred<Unit>()
            val model = Model {
                release.await()
                device(answer)
            }
            val r = runner()
            val run = r.start(IntakeSource.PASTE, work(ModelStage({ model }, 10_000)))
            r.shown()
            r.await { it is VerdictState.Checking }
            until { model.calls.get() == 1 }
            r.hidden(changing = true)
            r.shown()
            release.complete(Unit)
            r.join()
            assertEquals(run, (r.state.value as VerdictState.Done).run)
            assertEquals(1, model.calls.get())
            assertEquals(0, model.cancelled.get())
        }

    @Test
    fun aCheckStillReadingWhenTheAppLeavesNeverCallsTheModelUntilItIsBack() =
        runBlocking {
            val read = CompletableDeferred<Unit>()
            val works = AtomicInteger()
            val model = Model { device(answer) }
            val r = runner()
            val run = r.start(IntakeSource.SHARED_IMAGE, work(ModelStage({ model }, 10_000), works) { if (works.get() == 1) read.await() })
            r.shown()
            r.hidden() // left while the screenshot is still being read
            read.complete(Unit)
            until { logs.any { it.contains("paused reason=before-first") } }
            delay(100)
            assertEquals(0, model.calls.get()) // the stage refused to call while away
            r.shown()
            val done = r.await { it is VerdictState.Done } as VerdictState.Done
            assertEquals(run, done.run)
            assertEquals(2, works.get())
            assertEquals(1, model.calls.get())
        }

    @Test
    fun aSettledAnswerReachedWhileAwayStandsAndIsNotRunAgain() =
        runBlocking {
            val read = CompletableDeferred<Unit>()
            val works = AtomicInteger()
            val settled = IntakeResult(IntakeSource.PASTE, "a message", Verdict.FAKE, Verdict.FAKE, Stage.SETTLED, Reason.DEFINITION_MATCH, listOf("f"))
            val r = runner()
            val run =
                r.start(IntakeSource.PASTE) {
                    works.incrementAndGet()
                    read.await()
                    IntakeOutcome.Judged(settled) // the signature scan: no model
                }
            r.shown()
            r.hidden()
            read.complete(Unit)
            r.join()
            assertEquals(VerdictState.Done(run, settled), r.state.value)
            r.shown()
            delay(100)
            assertEquals(VerdictState.Done(run, settled), r.state.value)
            assertEquals(1, works.get())
        }

    @Test
    fun aFinishedVerdictIsNotRunAgainOnReturn() =
        runBlocking {
            val model = Model { device(answer) }
            val r = runner()
            val run = r.start(IntakeSource.PASTE, work(ModelStage({ model }, 10_000)))
            r.shown()
            r.join()
            val done = r.state.value
            r.hidden()
            r.shown()
            delay(100)
            assertEquals(done, r.state.value)
            assertEquals(run, (done as VerdictState.Done).run)
            assertEquals(1, model.calls.get())
        }

    @Test
    fun aCheckThatFinishesAsItIsHiddenRunsOnlyOnceOnReturn() =
        runBlocking {
            val entered = CountDownLatch(1)
            val release = CountDownLatch(1)
            val works = AtomicInteger()
            val r = runner()
            val judged = IntakeResult(IntakeSource.PASTE, "a message", Verdict.ASK, Verdict.FAKE, Stage.NEEDS_MODEL, Reason.RISK_SIGNALS, emptyList())
            val run =
                r.start(IntakeSource.PASTE) { onFloor ->
                    works.incrementAndGet()
                    onFloor(floor)
                    entered.countDown()
                    check(release.await(5, TimeUnit.SECONDS))
                    IntakeOutcome.Judged(judged)
                }
            try {
                r.shown()
                assertTrue(entered.await(5, TimeUnit.SECONDS))
                assertTrue(r.state.value is VerdictState.Checking)
                r.hidden()
                release.countDown()
                r.join()
                assertEquals(VerdictState.Done(run, judged), r.state.value)
                r.shown()
                r.join()
                delay(100)
                assertEquals(VerdictState.Done(run, judged), r.state.value)
                assertEquals("the completed work must not run again", 1, works.get())
            } finally {
                release.countDown()
            }
        }

    @Test
    fun anInterruptionNoticedAfterReturningRunsTheCheckAgainAtOnce() =
        runBlocking {
            // A frozen call's timeout fires as the process thaws, after the screen is back.
            val works = AtomicInteger()
            val r = runner()
            val run =
                r.start(IntakeSource.PASTE) { onFloor ->
                    onFloor(floor)
                    if (works.incrementAndGet() == 1) throw ModelInterrupted("timeout-while-away")
                    IntakeOutcome.Judged(IntakeResult(IntakeSource.PASTE, "a message", Verdict.ASK, Verdict.FAKE, Stage.NEEDS_MODEL, Reason.RISK_SIGNALS, emptyList()))
                }
            r.shown()
            val done = r.await { it is VerdictState.Done } as VerdictState.Done
            assertEquals(run, done.run)
            assertEquals(2, works.get())
        }

    @Test
    fun aNewCheckWhileAwayReplacesTheInterruptedOne() =
        runBlocking {
            val model = Model { n -> if (n == 1) awaitCancellation() else device(answer) }
            val r = runner()
            r.start(IntakeSource.PASTE, work(ModelStage({ model }, 10_000)))
            r.shown()
            r.await { it is VerdictState.Checking }
            until { model.calls.get() == 1 }
            r.hidden()
            until { model.cancelled.get() == 1 }
            val second = r.start(IntakeSource.DEBRIEF) { IntakeOutcome.NoText }
            r.join()
            r.shown()
            delay(100)
            assertEquals(VerdictState.Problem(second, IntakeOutcome.NoText), r.state.value)
            assertEquals(1, model.calls.get())
        }
}

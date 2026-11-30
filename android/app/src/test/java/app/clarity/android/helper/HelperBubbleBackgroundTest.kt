package app.clarity.android.helper

import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.intake.TextEngine
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.MessageCore
import app.clarity.android.model.ModelReply
import app.clarity.android.model.ModelStage
import app.clarity.android.model.TokenUsage
import app.clarity.android.model.VerdictModel
import app.clarity.android.verdict.VerdictRunner
import app.clarity.android.verdict.VerdictState
import app.clarity.ffi.Finalized
import app.clarity.ffi.Lang
import app.clarity.ffi.ModelVerdict
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.util.concurrent.atomic.AtomicInteger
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
 * T5.10, the bubble's side: the bubble's check ([HelperCheck.work], on the app's runner) is
 * cancelled when the bubble is collapsed mid-model call and runs again when it is expanded,
 * under the bubble's own run number, to a verdict. The cancelled call, which may have reached
 * the paid cloud, counts once against the daily [CloudCap]; the re-run counts its own call.
 */
class HelperBubbleBackgroundTest {
    private class Memory : CapStore {
        var day = ""
        var count = 0

        override fun read() = day to count

        override fun write(day: String, count: Int) {
            this.day = day
            this.count = count
        }
    }

    private class Core : MessageCore {
        override val stage = Stage.NEEDS_MODEL

        override fun cloudPrompt() = "PROMPT"

        override fun finalize(raw: String?): Finalized =
            if (raw == null) Finalized(Verdict.ASK, null, null) else Finalized(Verdict.FAKE, ModelVerdict(Verdict.FAKE, null, "r", Lang.EN), null)
    }

    /** The stable model (no Nano 4 on this phone), so every call may reach the cloud. */
    private class Model(val reply: suspend (Int) -> ModelReply) : VerdictModel {
        val calls = AtomicInteger()

        override suspend fun ask(prompt: String): ModelReply = reply(calls.incrementAndGet())
    }

    /** The engine path the helper uses: the floor, then the real model stage. */
    private class Engine(val stage: ModelStage) : TextEngine {
        override fun judge(source: IntakeSource, text: String): IntakeResult = throw AssertionError("the bubble uses check")

        override suspend fun check(source: IntakeSource, text: String, sender: String?, onFloor: (Provisional) -> Unit): IntakeResult {
            onFloor(Provisional(source, text, Verdict.ASK, Reason.RISK_SIGNALS, emptyList(), sender, null))
            val d = stage.decide(Core())
            return IntakeResult(source, text, Verdict.ASK, d.verdict, Stage.NEEDS_MODEL, Reason.RISK_SIGNALS, emptyList(), d.record, sender)
        }
    }

    private val message = Incoming("com.example.messages", null, "Your parcel is held, pay the fee at https://parcel.example", "Nadia Example")

    private suspend fun until(condition: () -> Boolean) =
        withTimeout(5_000) {
            while (!condition()) delay(5)
        }

    private fun cloud(text: String) = ModelReply(text, AnswerPath.CLOUD, TokenUsage(900, 40, 180))

    private fun device(text: String) = ModelReply(text, AnswerPath.ON_DEVICE, null)

    private val answer = """{"verdict":"FAKE","family":"none","reason":"Asks for a fee.","lang":"en"}"""

    private fun bubbleRun(reply: suspend (Int) -> ModelReply, check: suspend (VerdictRunner, Long, Model, CloudCap, Memory) -> Unit) =
        runBlocking {
            val store = Memory()
            val cap = CloudCap(store, { "2026-11-26" })
            val model = Model(reply)
            val runner = VerdictRunner(CoroutineScope(SupervisorJob() + Dispatchers.Default))
            // As HelperBubbleActivity does: start the check in onCreate, then onStart.
            val run = runner.start(IntakeSource.SHARED_TEXT, HelperCheck.work(Engine(ModelStage({ model }, 10_000)), message) { cap })
            runner.shown()
            check(runner, run, model, cap, store)
        }

    @Test
    fun collapsingTheBubbleMidCallCancelsItAndExpandingItRunsTheSameCheckAgain() =
        bubbleRun({ n -> if (n == 1) awaitCancellation() else cloud(answer) }) { runner, run, model, cap, _ ->
            until { model.calls.get() == 1 && runner.state.value is VerdictState.Checking }
            runner.hidden() // the bubble is collapsed
            until { cap.used() == 1 } // the cancelled call may have been billed: counted once
            delay(200)
            assertEquals(1, model.calls.get())
            assertTrue(runner.state.value is VerdictState.Checking)

            runner.shown() // expanded again
            runner.join()
            val done = runner.state.value as VerdictState.Done
            assertEquals(run, done.run) // the bubble's entry.run still matches: no "replaced" page
            assertEquals(Verdict.FAKE, done.result.verdict)
            assertEquals(2, model.calls.get())
            assertEquals(2, cap.used()) // the cancelled call once, the re-run's call once
        }

    @Test
    fun aCancelledCallIsCountedOnceAndAnOnDeviceRerunCostsNothing() =
        bubbleRun({ n -> if (n == 1) awaitCancellation() else device(answer) }) { runner, _, model, cap, _ ->
            until { model.calls.get() == 1 && runner.state.value is VerdictState.Checking }
            runner.hidden()
            until { cap.used() == 1 }
            runner.shown()
            runner.join()
            assertTrue(runner.state.value is VerdictState.Done)
            assertEquals(1, cap.used())
        }

    @Test
    fun aRotatedBubbleKeepsItsCallAndCountsItOnce() =
        bubbleRun({ delay(300); cloud(answer) }) { runner, _, model, cap, _ ->
            until { model.calls.get() == 1 }
            runner.hidden(changing = true)
            runner.shown()
            runner.join()
            assertTrue(runner.state.value is VerdictState.Done)
            assertEquals(1, model.calls.get())
            assertEquals(1, cap.used())
        }
}

package app.clarity.android.helper

import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.intake.TextEngine
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.ModelRecord
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The helper's check on a fake engine (the JVM cannot load the core): the message goes through
 * the intake path with its sender, the scan decides a settled message with no model call, the
 * model is asked only when needed and allowed, and the cap stops it. No real message is sent.
 */
class HelperCheckerTest {
    /** A fake engine: [floor] and [stage] are the scan's; [answer] is what the model stage ends with. */
    private class Engine(
        val stage: Stage,
        val floor: Verdict,
        val answer: Pair<Verdict, ModelRecord> = floor to ModelRecord.NOT_NEEDED,
        val families: List<String> = emptyList(),
    ) : TextEngine {
        var modelCalls = 0
        val seen = mutableListOf<Pair<String, String?>>()

        override fun judge(source: IntakeSource, text: String): IntakeResult = throw AssertionError("the helper uses check")

        override suspend fun check(source: IntakeSource, text: String, sender: String?, onFloor: (Provisional) -> Unit): IntakeResult {
            assertEquals(IntakeSource.SHARED_TEXT, source)
            seen += text to sender
            if (stage == Stage.SETTLED) return result(source, text, sender, floor, ModelRecord.NOT_NEEDED)
            onFloor(Provisional(source, text, floor, Reason.RISK_SIGNALS, families, sender, null))
            modelCalls++
            return result(source, text, sender, answer.first, answer.second)
        }

        private fun result(source: IntakeSource, text: String, sender: String?, verdict: Verdict, record: ModelRecord) =
            IntakeResult(source, text, floor, verdict, stage, Reason.RISK_SIGNALS, families, record, sender)
    }

    private class Memory : CapStore {
        var state = "" to 0

        override fun read() = state

        override fun write(day: String, count: Int) {
            state = day to count
        }
    }

    private fun cap(limit: Int = 10, store: Memory = Memory()) = CloudCap(store, { "2026-11-26" }, limit)

    private val message = Incoming("app.example.chat", "  Mira Example  ", "Your parcel is held.​ Pay the fee now")

    private val cloudAsk = Verdict.ASK to ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, model = AnsweringModel.CLOUD)

    @Test
    fun theMessageTakesTheIntakePathWithItsSenderAsTheFrom() = runBlocking {
        val engine = Engine(Stage.SETTLED, Verdict.FAKE, families = listOf("parcel-fee"))
        HelperChecker(engine, cap()).check(message)
        // Normalised as any intake text (the zero-width space removed) and the sender cleaned as a typed From.
        assertEquals(listOf("Your parcel is held. Pay the fee now" to "Mira Example"), engine.seen)
    }

    @Test
    fun aSettledFakeWarnsAtOnceWithNoModelCall() = runBlocking {
        val engine = Engine(Stage.SETTLED, Verdict.FAKE, families = listOf("parcel-fee"))
        var beforeModel = 0
        val d = HelperChecker(engine, cap()).check(message) { beforeModel++ }
        assertEquals(Warning.FAKE, d.warning)
        assertEquals(listOf("parcel-fee"), d.families)
        assertEquals(0, engine.modelCalls)
        assertEquals(0, beforeModel)
        assertEquals(0, d.cloudCalls)
        assertEquals(1, engine.seen.size)
    }

    @Test
    fun aMessageThatNeedsTheModelIsAskedOfItAfterThePrepareStep() = runBlocking {
        val engine = Engine(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.FAKE to ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.ON_DEVICE, model = AnsweringModel.NANO_V3))
        var beforeModel = 0
        val d = HelperChecker(engine, cap()).check(message) { beforeModel++ }
        assertEquals(1, beforeModel)
        assertEquals(1, engine.modelCalls)
        assertEquals(Warning.FAKE, d.warning)
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(0, d.cloudCalls)
    }

    @Test
    fun aCloudAnswerIsCountedAgainstTheCap() = runBlocking {
        val store = Memory()
        val d = HelperChecker(Engine(Stage.NEEDS_MODEL, Verdict.ASK, cloudAsk), cap(store = store)).check(message)
        assertEquals(Warning.ASK, d.warning)
        assertEquals(1, d.cloudCalls)
        assertEquals("2026-11-26" to 1, store.state)
    }

    @Test
    fun pastTheCapTheModelIsNotAskedAndTheUserIsAskedToTap() = runBlocking {
        val store = Memory()
        val c = cap(limit = 2, store = store)
        val engine = Engine(Stage.NEEDS_MODEL, Verdict.ASK, cloudAsk)
        val checker = HelperChecker(engine, c)
        repeat(2) { assertFalse(checker.check(message).modelSkipped) }
        var beforeModel = 0
        val d = checker.check(message) { beforeModel++ }
        assertEquals(Skip.CAP, d.skipped)
        assertEquals(Warning.TAP_TO_CHECK, d.warning)
        assertNull(d.result)
        assertEquals(2, engine.modelCalls)
        assertEquals(0, beforeModel)
        assertEquals("2026-11-26" to 2, store.state)
    }

    @Test
    fun pastTheCapATrustedSendersMessageStaysSilentAndAFakeFloorStillWarns() = runBlocking {
        assertEquals(Warning.NONE, HelperChecker(Engine(Stage.NEEDS_MODEL, Verdict.REAL), cap(limit = 0)).check(message).warning)
        assertEquals(Warning.FAKE, HelperChecker(Engine(Stage.NEEDS_MODEL, Verdict.FAKE), cap(limit = 0)).check(message).warning)
    }

    @Test
    fun nothingFoundOrATrustedSendersCleanMessageGetsNoNotificationAndNoModelCall() = runBlocking {
        for (sender in listOf("Kiran Example", "AX-ZEPHBK-S")) {
            val engine = Engine(Stage.NEEDS_MODEL, Verdict.REAL, Verdict.FAKE to ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD))
            var beforeModel = 0
            val d = HelperChecker(engine, cap()).check(message.copy(sender = sender)) { beforeModel++ }
            assertEquals(Warning.NONE, d.warning)
            assertEquals(Skip.NOTHING_FOUND, d.skipped)
            assertEquals(0, engine.modelCalls)
            assertEquals(0, beforeModel)
            assertEquals(0, d.cloudCalls)
        }
    }

    @Test
    fun aModelThatCouldNotRunInTheBackgroundLeadsToTapToCheck() = runBlocking {
        val failed = Verdict.ASK to ModelRecord(ModelOutcome.NO_ANSWER, failure = "UnknownException")
        val d = HelperChecker(Engine(Stage.NEEDS_MODEL, Verdict.ASK, failed), cap()).check(message)
        assertEquals(Warning.TAP_TO_CHECK, d.warning)
        assertEquals(1, d.cloudCalls)
    }

    @Test
    fun anEmptyMessageIsNeverJudged() = runBlocking {
        val engine = Engine(Stage.SETTLED, Verdict.FAKE)
        val d = HelperChecker(engine, cap()).check(message.copy(text = "​  "))
        assertEquals(Warning.NONE, d.warning)
        assertTrue(engine.seen.isEmpty())
    }
}

package app.clarity.android.model

import app.clarity.android.intake.ImageTextReader
import app.clarity.android.intake.IntakeInput
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakePipeline
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.TextEngine
import app.clarity.ffi.Finalized
import app.clarity.ffi.Lang
import app.clarity.ffi.ModelVerdict
import app.clarity.ffi.Reason
import app.clarity.ffi.Rejection
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.io.IOException
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The model stage with a fake model and a fake core, no network and no native library (the
 * JVM tests cannot load the arm64 core). The fake core stands in for `finalize_model_verdict`
 * with the answers the real core gives for the same inputs (pinned in ffi/tests/surface.rs and
 * the FFI smoke test: a REAL answer on a money request finalizes to ASK; a fenced or malformed
 * answer is finalize(None)). What these tests prove is the app's half: a settled message never
 * reaches the model, the raw answer reaches core unchanged, every failure reaches core as no
 * answer, the verdict shown is core's and never the model's, and the path is recorded.
 */
class ModelStageTest {
    private val fakeJson = """{"verdict":"FAKE","family":"none","reason":"Asks for an OTP to unblock an account.","lang":"en"}"""
    private val realJson = """{"verdict":"REAL","family":"none","reason":"Looks like a normal bank notice.","lang":"en"}"""

    /** Core's side for one message: [floor] for no answer, [answers] for an accepted raw answer. */
    private class FakeCore(
        override val stage: Stage,
        private val floor: Verdict,
        private val prompt: String? = "PROMPT",
        private val answers: Map<String, Finalized> = emptyMap(),
        private val rejection: Rejection = Rejection.MALFORMED,
    ) : MessageCore {
        val received = mutableListOf<String?>()
        var promptAsked = 0

        override fun cloudPrompt(): String? {
            promptAsked++
            return prompt
        }

        override fun finalize(raw: String?): Finalized {
            received += raw
            if (raw == null) return Finalized(floor, null, null)
            return answers[raw] ?: Finalized(floor, null, rejection)
        }
    }

    private class FakeModel(private val reply: suspend (String) -> ModelReply) : VerdictModel {
        val prompts = mutableListOf<String>()

        override suspend fun ask(prompt: String): ModelReply {
            prompts += prompt
            return reply(prompt)
        }
    }

    private fun cloud(text: String?) = ModelReply(text, AnswerPath.CLOUD, TokenUsage(900, 40, 180))

    private fun stage(model: VerdictModel?, timeout: Long = 1_000, backoff: Backoff = Backoff()) =
        ModelStage({ model }, timeout, backoff)

    private fun accepted(verdict: Verdict, answer: Verdict) =
        Finalized(verdict, ModelVerdict(answer, null, "reason", Lang.EN), null)

    @Test
    fun aSettledMessageNeverCallsTheModel() {
        val model = FakeModel { cloud(fakeJson) }
        for (floor in Verdict.entries) {
            val core = FakeCore(Stage.SETTLED, floor)
            val d = runBlocking { stage(model).decide(core) }
            assertEquals(floor, d.verdict)
            assertEquals(ModelOutcome.NOT_NEEDED, d.record.outcome)
            assertEquals(AnswerPath.NONE, d.record.path)
            assertFalse(d.record.asked)
            assertEquals(0, core.promptAsked)
            assertEquals(listOf<String?>(null), core.received)
        }
        assertTrue(model.prompts.isEmpty())
    }

    @Test
    fun aValidFakeAnswerRaisesTheVerdictThroughCore() {
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = mapOf(fakeJson to accepted(Verdict.FAKE, Verdict.FAKE)))
        val model = FakeModel { cloud(fakeJson) }
        val d = runBlocking { stage(model).decide(core) }
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(ModelOutcome.ACCEPTED, d.record.outcome)
        assertEquals(listOf("PROMPT"), model.prompts) // core's prompt, sent as built
        assertEquals(listOf<String?>(fakeJson), core.received) // the raw answer, unchanged
    }

    @Test
    fun aRealAnswerOnARiskSignalMessageIsNotReal() {
        // Core finalizes REAL on a money request to ASK (the invariant); the app must show
        // core's verdict, not the answer's.
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = mapOf(realJson to accepted(Verdict.ASK, Verdict.REAL)))
        val d = runBlocking { stage(FakeModel { cloud(realJson) }).decide(core) }
        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(ModelOutcome.ACCEPTED, d.record.outcome)
        assertEquals(listOf<String?>(realJson), core.received)
    }

    @Test
    fun malformedEmptyAndWrongSchemaAnswersGoToCoreVerbatimAndKeepTheFloor() {
        val answers =
            listOf(
                "```json\n$fakeJson\n```",
                "",
                "   ",
                """{"verdict":"FAKE"}""",
                """{"verdict":"SAFE","family":"none","reason":"x","lang":"en"}""",
                """{"verdict":"FAKE","family":"none","reason":"x","lang":"en","extra":1}""",
                "not json at all",
            )
        for (raw in answers) {
            val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
            val d = runBlocking { stage(FakeModel { cloud(raw) }).decide(core) }
            assertEquals(raw, Verdict.ASK, d.verdict)
            assertEquals(raw, ModelOutcome.REJECTED, d.record.outcome)
            assertEquals(raw, Rejection.MALFORMED, d.record.rejection)
            assertEquals(raw, listOf<String?>(raw), core.received)
        }
    }

    @Test
    fun aReplyWithNoTextIsNoAnswer() {
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.FAKE)
        val d = runBlocking { stage(FakeModel { cloud(null) }).decide(core) }
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertEquals(listOf<String?>(null), core.received)
    }

    @Test
    fun aTimeoutIsNoAnswerAndKeepsTheFloor() {
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = mapOf(realJson to accepted(Verdict.REAL, Verdict.REAL)))
        val slow = FakeModel {
            delay(10_000)
            cloud(realJson)
        }
        val d = runBlocking { stage(slow, timeout = 50).decide(core) }
        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertEquals("Timeout", d.record.failure)
        assertEquals(AnswerPath.NONE, d.record.path)
        assertEquals(listOf<String?>(null), core.received)
    }

    @Test
    fun anExceptionIsNoAnswerAndKeepsTheFloor() {
        for (e in listOf(IOException("offline"), IllegalStateException("bad state"), RuntimeException("x"))) {
            val core = FakeCore(Stage.NEEDS_MODEL, Verdict.FAKE)
            val d = runBlocking { stage(FakeModel { throw e }).decide(core) }
            assertEquals(Verdict.FAKE, d.verdict)
            assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
            assertEquals(e.javaClass.simpleName, d.record.failure)
            assertEquals(listOf<String?>(null), core.received)
        }
    }

    @Test
    fun noPromptOrNoModelMeansNoCall() {
        val model = FakeModel { cloud(fakeJson) }
        val overBudget = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, prompt = null)
        assertEquals(ModelOutcome.NO_PROMPT, runBlocking { stage(model).decide(overBudget) }.record.outcome)
        val noFirebase = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val d = runBlocking { stage(null).decide(noFirebase) }
        assertEquals(ModelOutcome.NO_MODEL, d.record.outcome)
        assertEquals(Verdict.ASK, d.verdict)
        assertTrue(model.prompts.isEmpty())
    }

    @Test
    fun theAnsweringPathIsRecorded() {
        for (path in listOf(AnswerPath.ON_DEVICE, AnswerPath.CLOUD)) {
            val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = mapOf(fakeJson to accepted(Verdict.FAKE, Verdict.FAKE)))
            val usage = TokenUsage(10, 20, 30)
            val d = runBlocking { stage(FakeModel { ModelReply(fakeJson, path, usage) }).decide(core) }
            assertEquals(path, d.record.path)
            assertEquals(usage, d.record.usage)
            assertTrue(d.record.asked)
        }
    }

    @Test
    fun aReserialisedDeviceObjectGoesToCoreAsTextAndIsRecordedAsAnObject() {
        // The on-device structured output (T5.3b): the decoded object, re-serialised, is what
        // core parses; a REAL answer on a risk message still finalizes through core to ASK.
        val obj = DeviceVerdict.answerJson(
            DeviceVerdict_MlKitCompanion().apply {
                verdict = "REAL"
                family = "none"
                reason = "Looks like a normal bank notice."
                lang = "en"
            },
        )
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = mapOf(realJson to accepted(Verdict.ASK, Verdict.REAL)))
        val d = runBlocking { stage(FakeModel { ModelReply(obj, AnswerPath.ON_DEVICE, null, AnswerForm.OBJECT) }).decide(core) }
        assertEquals(listOf<String?>(realJson), core.received)
        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(ModelOutcome.ACCEPTED, d.record.outcome)
        assertEquals(AnswerForm.OBJECT, d.record.form)
        assertTrue(d.record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, d.verdict).contains(" path=ON_DEVICE outcome=ACCEPTED "))
        assertTrue(d.record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, d.verdict).contains(" answer=OBJECT "))
    }

    @Test
    fun aDeviceReplyWithNoObjectIsNoAnswer() {
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val d = runBlocking { stage(FakeModel { ModelReply(null, AnswerPath.ON_DEVICE, null, AnswerForm.OBJECT) }).decide(core) }
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(listOf<String?>(null), core.received)
    }

    @Test
    fun theRecordReachesTheIntakeResult() {
        val record = ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, usage = TokenUsage(1, 2, 3))
        val engine =
            object : TextEngine {
                override fun judge(source: IntakeSource, text: String): IntakeResult =
                    IntakeResult(source, text, Verdict.ASK, Verdict.ASK, Stage.NEEDS_MODEL, Reason.CAUTION, emptyList())

                override suspend fun judgeWithModel(source: IntakeSource, text: String): IntakeResult =
                    judge(source, text).copy(verdict = Verdict.FAKE, model = record)
            }
        val pipeline = IntakePipeline(ImageTextReader { "" }, engine)
        val shared = runBlocking { pipeline.run(IntakeInput.Text("a message")) } as IntakeOutcome.Judged
        assertEquals(record, shared.result.model)
        assertEquals(AnswerPath.CLOUD, shared.result.model.path)
        val pasted = pipeline.typed(IntakeSource.PASTE, "a message") as IntakeOutcome.Judged
        assertEquals(Verdict.FAKE, pasted.result.verdict)
        assertEquals(record, pasted.result.model)
    }

    @Test
    fun aBusyAnswerBacksOffAndAnAnswerResetsIt() {
        var now = 0L
        val backoff = Backoff(now = { now }, initialMillis = 1_000, maxMillis = 4_000)
        var busy = true
        val model = FakeModel { if (busy) throw IllegalStateException("AICore says BUSY") else cloud(fakeJson) }
        val s = stage(model, backoff = backoff)
        val core = { FakeCore(Stage.NEEDS_MODEL, Verdict.ASK) }

        assertEquals(ModelOutcome.NO_ANSWER, runBlocking { s.decide(core()) }.record.outcome)
        assertEquals(ModelOutcome.BACKING_OFF, runBlocking { s.decide(core()) }.record.outcome)
        assertEquals(1, model.prompts.size)
        now = 1_000
        assertEquals(ModelOutcome.NO_ANSWER, runBlocking { s.decide(core()) }.record.outcome)
        now = 2_500 // the second busy answer doubled the span to 2,000
        assertEquals(ModelOutcome.BACKING_OFF, runBlocking { s.decide(core()) }.record.outcome)
        busy = false
        now = 3_000
        assertEquals(ModelOutcome.REJECTED, runBlocking { s.decide(core()) }.record.outcome)
        assertFalse(backoff.active())
    }

    @Test
    fun otherFailuresDoNotBackOff() {
        val backoff = Backoff()
        val s = stage(FakeModel { throw IOException("offline") }, backoff = backoff)
        runBlocking { s.decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) }
        assertFalse(backoff.active())
        assertTrue(Backoff.isBusy(RuntimeException("wrapped", IllegalStateException("PER_APP_BATTERY_USE_QUOTA_EXCEEDED"))))
        assertFalse(Backoff.isBusy(IOException("offline")))
    }

    @Test
    fun theLogLineCarriesCountsAndCostButNoText() {
        val record =
            ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, usage = TokenUsage(prompt = 1000, output = 50, thoughts = 150), millis = 1234)
        val line = record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.FAKE)
        assertEquals(
            "MODEL stage=NEEDS_MODEL floor=ASK final=FAKE path=CLOUD outcome=ACCEPTED rejection=- failure=- answer=- ms=1234 " +
                "prompt_tokens=1000 output_tokens=50 thought_tokens=150 cost_usd=0.003000",
            line,
        )
        val none = ModelRecord.NOT_NEEDED.logLine(Stage.SETTLED, Verdict.FAKE, Verdict.FAKE)
        assertTrue(none.endsWith("tokens=-"))
        assertNull(ModelRecord.NOT_NEEDED.usage)
    }
}

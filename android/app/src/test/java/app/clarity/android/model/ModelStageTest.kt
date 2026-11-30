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
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The model stage with a fake model and a fake core, no network and no native library (the
 * JVM tests cannot load the arm64 core). The fake core stands in for `finalize_model_verdict`
 * with the answers the real core gives for the same inputs (pinned in ffi/tests/surface.rs and
 * the FFI smoke test: a REAL answer on a money request finalizes to ASK; a malformed answer is
 * finalize(None)). What these tests prove is the app's half: a settled message never
 * reaches the model, the raw answer reaches core unchanged, every failure reaches core as no
 * answer, the verdict shown is core's and never the model's, and the path is recorded.
 */
class ModelStageTest {
    private val fakeJson = """{"verdict":"FAKE","family":"none","reason":"Asks for an OTP to unblock an account.","lang":"en"}"""
    private val realJson = """{"verdict":"REAL","family":"none","reason":"Looks like a normal bank notice.","lang":"en"}"""

    /** The SDK's thin wrapper, whose own class name says nothing about the real failure (T5.3f). */
    private class UnknownException(message: String, cause: Throwable) : RuntimeException(message, cause)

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

    private fun stage(model: VerdictModel?, timeout: Long = 1_000, backoff: Backoff = Backoff(), reserve: Long = 300) =
        ModelStage({ model }, timeout, backoff, retryReserveMillis = reserve)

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
    fun aCheckThatNeedsTheModelAsksForTheOnDevicePreparation() {
        var asked = 0
        val model = FakeModel { cloud(fakeJson) }
        val s = ModelStage({ model }, 1_000, Backoff(), retryReserveMillis = 300, prepare = { asked++ })
        runBlocking { s.decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) }
        assertEquals("a check that needs the model asks for the preparation", 1, asked)
    }

    @Test
    fun aSettledMessageDoesNotAskForThePreparation() {
        var asked = 0
        val s = ModelStage({ FakeModel { cloud(fakeJson) } }, 1_000, Backoff(), retryReserveMillis = 300, prepare = { asked++ })
        runBlocking { s.decide(FakeCore(Stage.SETTLED, Verdict.REAL)) }
        assertEquals(0, asked)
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
    fun aFencedDeviceAnswerGoesToCoreVerbatim() {
        // Nano's answer is the object in a Markdown fence (T5.3b); core accepts the wrapper
        // (T5.3e), so the app passes it on untouched, never stripping the fence itself.
        val fenced = "```json\n$fakeJson\n```"
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = mapOf(fenced to accepted(Verdict.FAKE, Verdict.FAKE)))
        val d = runBlocking { stage(FakeModel { ModelReply(fenced, AnswerPath.ON_DEVICE, null) }).decide(core) }
        assertEquals(listOf<String?>(fenced), core.received)
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(ModelOutcome.ACCEPTED, d.record.outcome)
        assertTrue(d.record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, d.verdict).contains(" path=ON_DEVICE outcome=ACCEPTED "))
    }

    @Test
    fun malformedEmptyAndWrongSchemaAnswersGoToCoreVerbatimAndKeepTheFloor() {
        val answers =
            listOf(
                "Here it is: $fakeJson",
                "```json\n$fakeJson\n```\nHope this helps!",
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
    fun aForeignCancellationIsNoAnswerAndKeepsTheFloor() {
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val model = FakeModel { throw CancellationException("cancelled inside the SDK") }
        val d = runBlocking { stage(model).decide(core) }
        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertEquals("CancellationException", d.record.failure)
        assertEquals("Cancelled", d.record.cause)
        assertEquals(listOf<String?>(null), core.received)
    }

    @Test
    fun aReallyCancelledJobStillPropagatesCancellation() =
        runBlocking {
            val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
            val entered = CompletableDeferred<Unit>()
            val job =
                launch {
                    stage(FakeModel {
                        entered.complete(Unit)
                        awaitCancellation()
                    }).decide(core)
                }
            entered.await()
            job.cancelAndJoin()
            assertTrue(job.isCancelled)
            assertTrue("cancellation never reaches core as a no-answer verdict", core.received.isEmpty())
        }

    @Test
    fun aBlockedFallbackIsNamedInTheLogWithoutAnySecretOrText() {
        // T8.8 finding 1: in the background the cloud fallback fails in ~0.1 s. The SDK hands
        // back a thin UnknownException; the real cause is a blocked network / AI Core refusal
        // below it. A URL, a host, invented secrets and the message text are in the messages on
        // purpose: none of them may reach the log line.
        val host = "verify.notice.example"
        val blocked =
            UnknownException(
                "Could not reach https://$host/claim?token=NEVER_LOG_TOKEN_ONE for Asha Nair " +
                    "transferring 0123456789 to 0001112223 (NEVER_LOG_ID_TWO)",
                java.net.UnknownHostException("Unable to resolve host $host"),
            )
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val d = runBlocking { stage(FakeModel { throw blocked }).decide(core) }

        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertEquals("UnknownException", d.record.failure)
        assertEquals("UnknownException|UnknownHostException", d.record.cause)

        val line = d.record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, d.verdict)
        assertTrue(line, line.contains("cause=UnknownException|UnknownHostException"))
        assertTrue(line, line.contains("failure=UnknownException"))
        // Every value that must never be logged is absent, though it was in the exception.
        assertFalse(line, line.contains("http") || line.contains(host))
        assertFalse(line, line.contains("NEVER_LOG_TOKEN_ONE") || line.contains("NEVER_LOG_ID_TWO"))
        assertFalse(line, line.contains("Asha") || line.contains("0123456789") || line.contains("0001112223") || line.contains("transfer"))
    }

    @Test
    fun aBackgroundRefusalAndConnectionRefusedAreNamedFromTheCauseChain() {
        // An AI Core background refusal carries a machine ErrorCode; a socket failure carries an
        // errno. Both are scanned for without copying the exception's human text.
        val bg =
            UnknownException(
                "background usage blocked, see https://help.notice.example/background for NEVER_LOG_MARKER_THREE",
                IllegalStateException("[ErrorCode 30] Background usage is blocked"),
            )
        assertEquals("UnknownException|IllegalStateException|error_code=30", FailureCause.describe(bg))

        val refused = java.net.SocketException("Connection refused at the other end (ECONNREFUSED)")
        assertEquals("SocketException|ECONNREFUSED", FailureCause.describe(refused))

        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.FAKE)
        val d = runBlocking { stage(FakeModel { throw bg }).decide(core) }
        val line = d.record.logLine(Stage.NEEDS_MODEL, Verdict.FAKE, d.verdict)
        assertTrue(line, line.contains("cause=UnknownException|IllegalStateException|error_code=30"))
        assertFalse(line, line.contains("help.notice.example") || line.contains("NEVER_LOG_MARKER_THREE"))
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
        val pasted = runBlocking { pipeline.typed(IntakeSource.PASTE, "a message", null) } as IntakeOutcome.Judged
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
            ModelRecord(
                ModelOutcome.ACCEPTED,
                AnswerPath.CLOUD,
                usage = TokenUsage(prompt = 1000, output = 50, thoughts = 150),
                millis = 1234,
                model = AnsweringModel.CLOUD,
            )
        val line = record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.FAKE)
        assertEquals(
            "MODEL stage=NEEDS_MODEL floor=ASK final=FAKE path=CLOUD outcome=ACCEPTED model=cloud rejection=- failure=- cause=- ms=1234 " +
                "stable_retry=no prompt_tokens=1000 output_tokens=50 thought_tokens=150 cost_usd=0.003000",
            line,
        )
        val none = ModelRecord.NOT_NEEDED.logLine(Stage.SETTLED, Verdict.FAKE, Verdict.FAKE)
        assertTrue(none.endsWith("tokens=-"))
        assertNull(ModelRecord.NOT_NEEDED.usage)
    }

    // ----- T5.3e: Nano 4 first, the stable model once more, then the cloud -----

    /** A model with a Nano 4 first try and a stable retry, each its own script. */
    private class TwoTier(
        private val first: suspend () -> ModelReply,
        private val stable: suspend () -> ModelReply,
        private val retry: Boolean = true,
    ) : VerdictModel {
        var firstCalls = 0
        var stableCalls = 0

        override suspend fun hasStableRetry() = retry

        override suspend fun ask(prompt: String): ModelReply {
            firstCalls++
            return first()
        }

        override suspend fun askStable(prompt: String): ModelReply {
            stableCalls++
            return stable()
        }
    }

    private fun nano4(text: String?) = ModelReply(text, AnswerPath.ON_DEVICE, null, AnsweringModel.NANO_V4_FAST)

    private fun nano3(text: String?) = ModelReply(text, AnswerPath.ON_DEVICE, null, AnsweringModel.NANO_V3)

    private val fenced = "```json\n$fakeJson"

    private fun coreAccepting(vararg raw: String) =
        FakeCore(Stage.NEEDS_MODEL, Verdict.ASK, answers = raw.associateWith { accepted(Verdict.FAKE, Verdict.FAKE) })

    @Test
    fun anAcceptedNanoFourAnswerIsNeverRetried() {
        val core = coreAccepting(fenced)
        val m = TwoTier({ nano4(fenced) }, { nano3(fakeJson) })
        val d = runBlocking { stage(m).decide(core) }
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(AnsweringModel.NANO_V4_FAST, d.record.model)
        assertNull(d.record.retry)
        assertEquals(1, m.firstCalls)
        assertEquals(0, m.stableCalls)
        assertEquals(listOf<String?>(fenced), core.received)
    }

    @Test
    fun aRejectedNanoFourAnswerIsAskedOnceMoreOfTheStableModel() {
        val core = coreAccepting(fakeJson)
        val m = TwoTier({ nano4("""{"verdict":"FAKE""") }, { nano3(fakeJson) })
        val d = runBlocking { stage(m).decide(core) }
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(ModelOutcome.ACCEPTED, d.record.outcome)
        assertEquals(AnsweringModel.NANO_V3, d.record.model)
        assertEquals(1, m.stableCalls)
        // Every raw answer went to core, the first rejected one included, and nothing else did.
        assertEquals(listOf<String?>("""{"verdict":"FAKE""", fakeJson), core.received)
        val r = d.record.retry ?: throw AssertionError("no retry recorded")
        assertEquals(AnsweringModel.NANO_V4_FAST, r.model)
        assertEquals(ModelOutcome.REJECTED, r.outcome)
        assertEquals(Rejection.MALFORMED, r.rejection)
        val line = d.record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, d.verdict)
        assertTrue(line, line.contains(" model=nano-v3 "))
        assertTrue(line, line.contains(" stable_retry=yes first_model=nano-v4-fast first_outcome=REJECTED first_rejection=MALFORMED "))
    }

    @Test
    fun aNanoFourFailureOrTimeoutIsAskedOnceMoreOfTheStableModel() {
        for (fail in listOf<suspend () -> ModelReply>({ throw IllegalStateException("on-device failed") }, { delay(10_000); nano4(fakeJson) }, { nano4(null) })) {
            val core = coreAccepting(fakeJson)
            val m = TwoTier(fail, { nano3(fakeJson) })
            val d = runBlocking { stage(m, timeout = 2_000, reserve = 1_000).decide(core) }
            assertEquals(Verdict.FAKE, d.verdict)
            assertEquals(AnsweringModel.NANO_V3, d.record.model)
            assertEquals(1, m.stableCalls)
            assertEquals(ModelOutcome.NO_ANSWER, d.record.retry?.outcome)
        }
    }

    @Test
    fun theStableRetryHappensAtMostOnce() {
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val m = TwoTier({ nano4("junk") }, { nano3("more junk") })
        val d = runBlocking { stage(m).decide(core) }
        assertEquals(1, m.firstCalls)
        assertEquals(1, m.stableCalls)
        assertEquals(Verdict.ASK, d.verdict)
        assertEquals(ModelOutcome.REJECTED, d.record.outcome)
        assertEquals(listOf<String?>("junk", "more junk"), core.received)
        // Both failing as exceptions: floor through finalize(None), still one retry.
        val core2 = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val both = TwoTier({ throw IOException("a") }, { throw IOException("b") })
        val d2 = runBlocking { stage(both).decide(core2) }
        assertEquals(1, both.stableCalls)
        assertEquals(ModelOutcome.NO_ANSWER, d2.record.outcome)
        assertEquals("IOException", d2.record.failure)
        assertEquals(Verdict.ASK, d2.verdict)
        assertEquals(listOf<String?>(null), core2.received)
    }

    @Test
    fun noRetryWithoutANanoFourFirstTry() {
        // The stable model was the first try: a rejection is final, the SDK already fell back to the cloud.
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val m = TwoTier({ nano3("junk") }, { nano3(fakeJson) }, retry = false)
        val d = runBlocking { stage(m).decide(core) }
        assertEquals(1, m.firstCalls)
        assertEquals(0, m.stableCalls)
        assertEquals(ModelOutcome.REJECTED, d.record.outcome)
        assertNull(d.record.retry)
    }

    @Test
    fun aBusyAnswerIsNotRetriedAndBacksOff() {
        val backoff = Backoff()
        val m = TwoTier({ throw IllegalStateException("AICore says BUSY") }, { nano3(fakeJson) })
        val d = runBlocking { stage(m, backoff = backoff).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) }
        assertEquals(0, m.stableCalls)
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertTrue(backoff.active())
    }

    @Test
    fun theWholeMessageStaysInsideOneBudget() {
        val core = coreAccepting(fakeJson)
        // The first try takes everything it is allowed (budget less reserve); the retry gets the rest.
        val slowFirst = TwoTier({ delay(10_000); nano4(fakeJson) }, { nano3(fakeJson) })
        val d = runBlocking { stage(slowFirst, timeout = 1_000, reserve = 400).decide(core) }
        assertEquals(Verdict.FAKE, d.verdict)
        assertEquals(AnsweringModel.NANO_V3, d.record.model)
        assertEquals("Timeout", d.record.retry?.failure)
        assertTrue("first try was held to its share: ${d.record.retry?.millis}", (d.record.retry?.millis ?: 9_999) < 900)
        // A stable retry that is itself slow ends at the budget, not later.
        val slowBoth = TwoTier({ delay(10_000); nano4(fakeJson) }, { delay(10_000); nano3(fakeJson) })
        val started = System.currentTimeMillis()
        val d2 = runBlocking { stage(slowBoth, timeout = 1_000, reserve = 400).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) }
        assertTrue("took ${System.currentTimeMillis() - started} ms", System.currentTimeMillis() - started < 1_800)
        assertEquals(ModelOutcome.NO_ANSWER, d2.record.outcome)
        assertEquals("Timeout", d2.record.failure)
        assertEquals(1, slowBoth.stableCalls)
    }

    @Test
    fun noTimeLeftMeansNoRetry() {
        var now = 0L
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val m = TwoTier({ now += 5_000; nano4("junk") }, { nano3(fakeJson) })
        val d = runBlocking { ModelStage({ m }, 5_000, Backoff(), { now }, 1_000).decide(core) }
        assertEquals(0, m.stableCalls)
        assertEquals(ModelOutcome.REJECTED, d.record.outcome)
        assertNull(d.record.retry)
    }

    @Test
    fun aSettledMessageNeverTouchesEitherTier() {
        val m = TwoTier({ nano4(fakeJson) }, { nano3(fakeJson) })
        val d = runBlocking { stage(m).decide(FakeCore(Stage.SETTLED, Verdict.REAL)) }
        assertEquals(Verdict.REAL, d.verdict)
        assertEquals(0, m.firstCalls + m.stableCalls)
    }

    @Test
    fun theCloudIsReachedOnlyByTheStableTry() {
        // Nano 4's slot answers on the device or fails; only askStable can come back from the cloud.
        val core = coreAccepting(fakeJson)
        val m = TwoTier({ nano4("junk") }, { cloud(fakeJson) })
        val d = runBlocking { stage(m).decide(core) }
        assertEquals(AnsweringModel.CLOUD, d.record.model)
        assertEquals(AnswerPath.CLOUD, d.record.path)
        assertEquals(AnsweringModel.NANO_V4_FAST, d.record.retry?.model)
        assertTrue(d.record.logLine(Stage.NEEDS_MODEL, Verdict.ASK, d.verdict).contains("model=cloud"))
    }

    // ----- T5.10: the app leaving the foreground is not a model failure -----

    /** A guard the test moves: [away] is the app out of the foreground, [leaves] counts departures. */
    private class Guard : CallGuard() {
        @Volatile var away = false

        @Volatile var left = 0L

        fun leave() {
            left++
            away = true
        }

        override fun mayCall() = !away

        override fun leaves() = left
    }

    private fun interrupted(block: suspend () -> Unit): ModelInterrupted? =
        try {
            runBlocking { block() }
            null
        } catch (e: ModelInterrupted) {
            e
        }

    @Test
    fun aModelInterruptionIsNeverConvertedToAFailedCall() {
        val model = FakeModel { throw ModelInterrupted("background") }
        val e = interrupted { stage(model).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) }
        assertEquals("background", e?.why)
    }

    @Test
    fun noCallStartsWhileTheAppIsAway() {
        val model = FakeModel { cloud(fakeJson) }
        val guard = Guard().apply { leave() }
        val core = FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)
        val e = interrupted { withContext(guard) { stage(model).decide(core) } }
        assertEquals("before-first", e?.why)
        assertTrue(model.prompts.isEmpty())
    }

    @Test
    fun noStableRetryStartsWhileTheAppIsAway() {
        val guard = Guard()
        val model = TwoTier(first = { guard.leave(); nano4("not json") }, stable = { nano3(fakeJson) })
        val e = interrupted { withContext(guard) { stage(model, timeout = 5_000).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) } }
        assertEquals("before-retry", e?.why)
        assertEquals(1, model.firstCalls)
        assertEquals(0, model.stableCalls)
    }

    @Test
    fun aTimeoutWhileTheAppWasAwayIsNotAModelFailure() {
        // The freezer stops the process mid-call; the timeout fires when it thaws, the app back.
        val guard = Guard()
        val backoff = Backoff()
        val model = FakeModel {
            guard.leave()
            guard.away = false
            delay(5_000)
            cloud(fakeJson)
        }
        val e = interrupted { withContext(guard) { stage(model, timeout = 100, backoff = backoff).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) } }
        assertEquals("timeout-while-away", e?.why)
        assertFalse(backoff.active())
    }

    @Test
    fun aFailureWhileTheAppWasAwayIsNotAModelFailureAndStartsNoBackoff() {
        val guard = Guard()
        val backoff = Backoff()
        val model = FakeModel {
            guard.leave()
            throw UnknownException("BUSY", IOException("blocked"))
        }
        val e = interrupted { withContext(guard) { stage(model, backoff = backoff).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) } }
        assertEquals("failure-while-away", e?.why)
        assertFalse(backoff.active())
    }

    @Test
    fun aTimeoutInTheForegroundIsStillATimeout() {
        val guard = Guard()
        val model = FakeModel {
            delay(5_000)
            cloud(fakeJson)
        }
        val d = runBlocking { withContext(guard) { stage(model, timeout = 100).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) } }
        assertEquals(ModelOutcome.NO_ANSWER, d.record.outcome)
        assertEquals("Timeout", d.record.failure)
    }

    @Test
    fun theMeterCountsAStableCallInFlightOnceAndNotANano4OrAnOnDeviceAnswer() {
        // The stable try (which may reach the cloud) is cancelled mid-call: counted once.
        val meter = CloudCallMeter()
        val model = TwoTier(first = { nano4("not json") }, stable = { awaitCancellation() })
        runBlocking {
            val job = launch(meter) { stage(model, timeout = 5_000).decide(FakeCore(Stage.NEEDS_MODEL, Verdict.ASK)) }
            while (model.stableCalls == 0) delay(5)
            job.cancelAndJoin()
        }
        assertEquals(1, meter.unanswered())

        // A Nano 4 first try cannot reach the cloud; a stable answer on the device costs nothing.
        val onDevice = CloudCallMeter()
        runBlocking {
            withContext(onDevice) {
                stage(TwoTier(first = { nano4("not json") }, stable = { nano3(fakeJson) })).decide(coreAccepting(fakeJson))
            }
        }
        assertEquals(0, onDevice.unanswered())
    }
}

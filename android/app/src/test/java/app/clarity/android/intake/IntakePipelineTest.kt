package app.clarity.android.intake

import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.io.IOException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class IntakePipelineTest {
    private class Recorder : TextEngine {
        val seen = mutableListOf<Pair<IntakeSource, String>>()

        override fun judge(source: IntakeSource, text: String): IntakeResult {
            seen += source to text
            return IntakeResult(source, text, Verdict.ASK, Verdict.ASK, Stage.SETTLED, Reason.CAUTION, emptyList())
        }
    }

    private fun pipeline(engine: TextEngine, reader: ImageTextReader = ImageTextReader { "" }) =
        IntakePipeline(reader, engine)

    @Test
    fun sharedTextReachesTheEngineNormalised() {
        val engine = Recorder()
        val out = runBlocking { pipeline(engine).run(IntakeInput.Text("Pay Rs 10  now")) }
        assertTrue(out is IntakeOutcome.Judged)
        assertEquals(listOf(IntakeSource.SHARED_TEXT to "Pay Rs 10 now"), engine.seen)
    }

    @Test
    fun imagesAreReadAndJoinedWithTheCaption() {
        val engine = Recorder()
        val texts = mapOf("content://s.example/1" to "first  page", "content://s.example/2" to "second page\r\n")
        val reader = ImageTextReader { texts.getValue(it) }
        val input = IntakeInput.Images(texts.keys.toList(), "caption")
        runBlocking { pipeline(engine, reader).run(input) }
        assertEquals(listOf(IntakeSource.SHARED_IMAGE to "caption\n\nfirst page\n\nsecond page"), engine.seen)
    }

    @Test
    fun aScreenshotWithNoTextNeverReachesTheEngine() {
        val engine = Recorder()
        val out = runBlocking { pipeline(engine).run(IntakeInput.Images(listOf("content://s.example/1"), "")) }
        assertEquals(IntakeOutcome.NoText, out)
        assertTrue(engine.seen.isEmpty())
    }

    @Test
    fun anUnreadableImageIsReportedAndNotJudged() {
        val engine = Recorder()
        val failing = ImageTextReader { throw IOException("gone") }
        val out = runBlocking { pipeline(engine, failing).run(IntakeInput.Images(listOf("content://s.example/1"), "caption")) }
        assertEquals(IntakeOutcome.Unreadable("IOException"), out)
        assertTrue(engine.seen.isEmpty())
    }

    @Test
    fun rejectedSharesMapToOutcomes() {
        val engine = Recorder()
        val p = pipeline(engine)
        assertEquals(IntakeOutcome.NoText, runBlocking { p.run(IntakeInput.Rejected(Rejection.EMPTY)) })
        assertEquals(IntakeOutcome.Unsupported, runBlocking { p.run(IntakeInput.Rejected(Rejection.UNSUPPORTED)) })
        assertTrue(engine.seen.isEmpty())
    }

    @Test
    fun pasteAndDebriefReachTheEngineWithTheirSource() {
        val engine = Recorder()
        val p = pipeline(engine)
        runBlocking {
            p.typed(IntakeSource.PASTE, "  a message ", null)
            p.typed(IntakeSource.DEBRIEF, "they asked for my code", null)
        }
        assertEquals(
            listOf(IntakeSource.PASTE to "a message", IntakeSource.DEBRIEF to "they asked for my code"),
            engine.seen,
        )
        assertEquals(IntakeOutcome.NoText, runBlocking { p.typed(IntakeSource.PASTE, "  \n ", null) })
        assertEquals(2, engine.seen.size)
    }

    /** An engine that records the sender and reports a floor before answering, as the core engine does for NEEDS_MODEL. */
    private class SenderRecorder : TextEngine {
        val senders = mutableListOf<String?>()
        val events = mutableListOf<String>()

        override fun judge(source: IntakeSource, text: String): IntakeResult =
            IntakeResult(source, text, Verdict.ASK, Verdict.ASK, Stage.NEEDS_MODEL, Reason.CAUTION, emptyList())

        override suspend fun check(
            source: IntakeSource,
            text: String,
            sender: String?,
            onFloor: (Provisional) -> Unit,
        ): IntakeResult {
            senders += sender
            onFloor(Provisional(source, text, Verdict.ASK, Reason.CAUTION, emptyList(), sender, null))
            events += "answered"
            return judge(source, text).copy(verdict = Verdict.FAKE, sender = sender)
        }
    }

    @Test
    fun theTypedFromReachesTheEngineCleanedAndBlankIsNone() {
        val engine = SenderRecorder()
        val p = pipeline(engine)
        runBlocking {
            p.typed(IntakeSource.PASTE, "a message", "  AX-ZEPHBK-S ")
            p.typed(IntakeSource.DEBRIEF, "the caller wanted a fee", "0123456789")
            p.typed(IntakeSource.PASTE, "a message", "   ")
            p.typed(IntakeSource.PASTE, "a message", null)
        }
        assertEquals(listOf("AX-ZEPHBK-S", "0123456789", null, null), engine.senders)
    }

    @Test
    fun aShareHasNoSender() {
        val engine = SenderRecorder()
        runBlocking { pipeline(engine).run(IntakeInput.Text("a message")) }
        assertEquals(listOf<String?>(null), engine.senders)
    }

    @Test
    fun theFloorArrivesBeforeTheAnswer() {
        val engine = SenderRecorder()
        val p = pipeline(engine)
        val out = runBlocking { p.typed(IntakeSource.PASTE, "a message", null) { engine.events += "floor ${it.floor}" } }
        assertEquals(listOf("floor ASK", "answered"), engine.events)
        assertEquals(Verdict.FAKE, (out as IntakeOutcome.Judged).result.verdict)
    }

    @Test
    fun aLongFromIsCappedAndTrimmed() {
        assertEquals(null, cleanSender(null))
        assertEquals(null, cleanSender(" \t "))
        assertEquals("ZEPHBK", cleanSender(" ZEPHBK "))
        assertEquals(MAX_SENDER_LENGTH, cleanSender("A".repeat(200))!!.length)
    }
}

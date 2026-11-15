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
        p.typed(IntakeSource.PASTE, "  a message ")
        p.typed(IntakeSource.DEBRIEF, "they asked for my code")
        assertEquals(
            listOf(IntakeSource.PASTE to "a message", IntakeSource.DEBRIEF to "they asked for my code"),
            engine.seen,
        )
        assertEquals(IntakeOutcome.NoText, p.typed(IntakeSource.PASTE, "  \n "))
        assertEquals(2, engine.seen.size)
    }
}

package app.clarity.android.submit

import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.report.ReportChannel
import app.clarity.android.report.ReportRecord
import app.clarity.android.report.ServerTimestamp
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SubmissionTest {
    private class RecordingSink : SubmissionSink {
        val calls = mutableListOf<Pair<String, Map<String, Any>>>()

        override fun create(id: String, document: Map<String, Any>): Boolean {
            calls += id to document
            return true
        }
    }

    /** A stand-in for core's `redact` (the JVM tests cannot load the arm64 core). */
    private val redact: (String) -> String = { it.map { c -> if (c.isDigit()) '#' else c }.joinToString("") }
    private val raw = "Your parcel is held. Pay Rs 49 at https://parcel-desk.example/fee or call 0123456789."
    private val id = "aB3_-random22chars0000"

    private fun record(verdict: Verdict = Verdict.ASK, text: String = redact(raw)) =
        ReportRecord(
            id = id,
            text = text,
            verdict = verdict,
            stage = Stage.NEEDS_MODEL,
            definitionsVersion = 3,
            lang = "en",
            channel = ReportChannel.SMS,
            families = listOf("courier-fee"),
            modelPath = AnswerPath.ON_DEVICE,
            model = AnsweringModel.NANO_V4_FAST,
            createdAtMillis = 1_700_000_000_000,
            sender = "0123456789",
        )

    @Test
    fun theShownTextIsExactlyTheTextThatIsWritten() {
        val content = ConsentContent.from(record(Verdict.ASK))!!
        assertEquals(redact(raw), content.displayedText)
        assertEquals("the screen shows the exact map value", content.displayedText, content.document["text"])

        val sink = RecordingSink()
        assertTrue(Submission.send(content, Consent.Accepted, sink))
        assertEquals(1, sink.calls.size)
        assertEquals(id, sink.calls[0].first)
        assertEquals("the sink gets the exact shown map", content.document, sink.calls[0].second)
        assertEquals("the sink's text is the screen's text", content.displayedText, sink.calls[0].second["text"])
    }

    @Test
    fun nothingIsWrittenUntilConsentIsAccepted() {
        val content = ConsentContent.from(record(Verdict.FAKE))!!
        val sink = RecordingSink()
        assertFalse(Submission.send(content, Consent.NotGiven, sink))
        assertFalse("a second attempt without consent still writes nothing", Submission.send(content, Consent.NotGiven, sink))
        assertTrue(sink.calls.isEmpty())
        assertTrue(Submission.send(content, Consent.Accepted, sink))
        assertEquals(1, sink.calls.size)
    }

    @Test
    fun theRichResultKeepsConsentGatingAndCarriesQueuedSeparately() {
        val content = ConsentContent.from(record(Verdict.ASK))!!
        val calls = mutableListOf<Pair<String, Map<String, Any>>>()
        val sink = SubmissionResultSink { id, document ->
            calls += id to document
            SubmissionResult.QUEUED
        }
        assertEquals(SubmissionResult.FAILED, Submission.sendResult(content, Consent.NotGiven, sink))
        assertTrue(calls.isEmpty())
        assertEquals(SubmissionResult.QUEUED, Submission.sendResult(content, Consent.Accepted, sink))
        assertEquals(listOf(id to content.document), calls)
    }

    @Test
    fun aRealVerdictHasNoConsentContent() {
        assertNull(ConsentContent.from(record(Verdict.REAL)))
    }

    @Test
    fun theWrittenDocumentCarriesNoIdentity() {
        val content = ConsentContent.from(record(Verdict.ASK))!!
        val flat = content.document.toString()
        assertFalse(flat.contains("0123456789"))
        assertFalse(flat.contains("courier-fee"))
        assertFalse(flat.contains(id))
        assertEquals(ServerTimestamp, content.document["created_at"])
        assertEquals(mapOf("accepted" to true, "screen" to CONSENT_SCREEN_VERSION), content.document["consent"])
    }
}

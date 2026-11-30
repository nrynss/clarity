package app.clarity.android.report

import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.ModelRecord
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReportRecordTest {
    private class MemoryStore(var doc: String? = null) : ReportStore {
        var saves = 0

        override fun load(): String? = doc

        override fun save(document: String) {
            doc = document
            saves++
        }
    }

    /** A stand-in for core's `redact` (the JVM tests cannot load the arm64 core): digits become `#`. */
    private val redact: (String) -> String = { it.map { c -> if (c.isDigit()) '#' else c }.joinToString("") }

    private val raw = "Your parcel is held. Pay Rs 49 at https://parcel-desk.example/fee or call 0123456789."

    private fun result(
        verdict: Verdict = Verdict.FAKE,
        source: IntakeSource = IntakeSource.SHARED_TEXT,
        sender: String? = null,
        stage: Stage = Stage.NEEDS_MODEL,
    ) = IntakeResult(
        source = source,
        text = raw,
        floor = Verdict.ASK,
        verdict = verdict,
        stage = stage,
        reason = Reason.RISK_SIGNALS,
        families = listOf("courier-fee"),
        model = ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.ON_DEVICE, model = AnsweringModel.NANO_V4_FAST),
        sender = sender,
        definitionsVersion = 3,
    )

    private fun record(
        id: String = ReportRecord.newId(),
        now: Long = 1_700_000_000_000,
        sender: String? = "0123456789",
        verdict: Verdict = Verdict.FAKE,
    ) = ReportRecord.create(result(verdict = verdict, sender = sender), ReportChannel.SMS, redact, now, id)!!

    @Test
    fun theRecordHoldsTheRedactedTextNeverTheRaw() {
        val r = record()
        assertEquals(redact(raw), r.text)
        assertFalse(r.text.contains("0123456789"))
        assertFalse(r.toJson().toString().contains(raw))
        assertEquals(Verdict.FAKE, r.verdict)
        assertEquals(Stage.NEEDS_MODEL, r.stage)
        assertEquals(3L, r.definitionsVersion)
        assertEquals("en", r.lang)
        assertEquals(ReportChannel.SMS, r.channel)
        assertEquals(listOf("courier-fee"), r.families)
        assertEquals(AnswerPath.ON_DEVICE, r.modelPath)
        assertEquals(AnsweringModel.NANO_V4_FAST, r.model)
        assertEquals(ReportState.SAVED, r.state)
    }

    @Test
    fun realIsNeverReported() {
        assertNull(ReportRecord.create(result(verdict = Verdict.REAL), ReportChannel.SMS, redact))
        val repo = ReportRepository(MemoryStore())
        assertFalse(repo.add(record().copy(verdict = Verdict.REAL)))
        assertEquals(0, repo.count())
        assertNull(record().copy(verdict = Verdict.REAL).submission(1))
    }

    @Test
    fun aMessageThatRedactsToNothingIsNotReported() {
        assertNull(ReportRecord.create(result(), ReportChannel.SMS, { " " }))
    }

    @Test
    fun idsAreRandomAndInTheSubmissionAlphabet() {
        val ids = (1..200).map { ReportRecord.newId() }
        assertEquals(200, ids.toSet().size)
        for (id in ids) assertTrue(id, Regex("^[A-Za-z0-9_-]{1,64}$").matches(id))
        assertTrue(ReportRecord.validId("a"))
        assertFalse(ReportRecord.validId(""))
        assertFalse(ReportRecord.validId("a".repeat(65)))
        assertFalse(ReportRecord.validId("has space"))
        assertFalse(ReportRecord.validId("dot.ted"))
    }

    @Test
    fun theChannelDefaultsToWhatTheIntakeKnows() {
        assertEquals(ReportChannel.CALL, ReportChannel.known(IntakeSource.DEBRIEF))
        assertNull(ReportChannel.known(IntakeSource.SHARED_TEXT))
        assertNull(ReportChannel.known(IntakeSource.SHARED_IMAGE))
        assertNull(ReportChannel.known(IntakeSource.PASTE))
        assertEquals(listOf("sms", "whatsapp", "call"), ReportChannel.entries.map { it.code })
    }

    @Test
    fun recordsRoundTripAcrossRepositories() {
        val store = MemoryStore()
        val a = record(now = 1, sender = "AX-ZEPHBK-S")
        val b = record(now = 2, sender = null)
        val c = ReportRecord.create(result(verdict = Verdict.ASK, source = IntakeSource.DEBRIEF, stage = Stage.SETTLED), ReportChannel.CALL, redact, 3)!!
        ReportRepository(store).apply {
            assertTrue(add(a))
            assertTrue(add(b))
            assertTrue(add(c))
        }
        // A new repository over the same store: what a force-stop and a restart see.
        val again = ReportRepository(store)
        assertEquals(listOf(a, b, c), again.all())
        assertEquals("AX-ZEPHBK-S", again.all()[0].sender)
        assertNull(again.all()[1].sender)
        assertEquals(Stage.SETTLED, again.all()[2].stage)
    }

    @Test
    fun theSenderIsStoredApartFromTheContractFields() {
        val r = record(sender = "0123456789")
        val json = r.toJson()
        assertEquals("0123456789", json["local"].toString().let { Regex("\"sender\":\"([^\"]+)\"").find(it)!!.groupValues[1] })
        assertFalse(json.keys.contains("sender"))
    }

    @Test
    fun malformedDocumentsReadAsEmpty() {
        val bad =
            listOf(
                "",
                "not json",
                "[]",
                "{}",
                "{\"reports\":{}}",
                "{\"reports\":\"x\"}",
                "{\"reports\":[",
                "null",
            )
        for (doc in bad) assertEquals(doc, emptyList<ReportRecord>(), ReportRepository(MemoryStore(doc)).all())
    }

    @Test
    fun aMalformedRecordIsSkippedAndTheRestKept() {
        val good = record()
        val doc =
            "{\"schema\":1,\"reports\":[" +
                "{\"id\":\"bad id\"}," +
                good.toJson() + "," +
                good.toJson().toString().replace("\"FAKE\"", "\"REAL\"").replace(good.id, "realOne") + "," +
                good.toJson().toString().replace("\"needs_model\"", "\"later\"").replace(good.id, "badStage") +
                "]}"
        assertEquals(listOf(good), ReportRepository(MemoryStore(doc)).all())
    }

    @Test
    fun theCapDropsTheOldestFirst() {
        val store = MemoryStore()
        val repo = ReportRepository(store, cap = 3)
        val records = (1..5).map { record(id = "r$it", now = it.toLong()) }
        records.forEach { repo.add(it) }
        assertEquals(listOf("r3", "r4", "r5"), repo.all().map { it.id })
        assertEquals(listOf("r3", "r4", "r5"), ReportRepository(store, cap = 3).all().map { it.id })
        // A stored document over the cap is cut on read too.
        assertEquals(listOf("r4", "r5"), ReportRepository(store, cap = 2).all().map { it.id })
    }

    @Test
    fun theSameIdIsNotStoredTwice() {
        val repo = ReportRepository(MemoryStore())
        val r = record(id = "once")
        repo.add(r)
        repo.add(r)
        assertEquals(1, repo.count())
    }

    @Test
    fun theSubmissionIsExactlyTheInputContract() {
        val r = record(sender = "0123456789")
        val doc = r.submission(consentScreen = 1)!!
        assertEquals(
            listOf("schema", "text", "verdict", "stage", "definitions_version", "lang", "channel", "consent", "created_at"),
            doc.keys.toList(),
        )
        assertEquals(1, doc["schema"])
        assertEquals(r.text, doc["text"])
        assertEquals("FAKE", doc["verdict"])
        assertEquals("needs_model", doc["stage"])
        assertEquals(3L, doc["definitions_version"])
        assertEquals("en", doc["lang"])
        assertEquals("sms", doc["channel"])
        assertEquals(mapOf("accepted" to true, "screen" to 1), doc["consent"])
        assertEquals(ServerTimestamp, doc["created_at"])
        // Never a sender, a number, the id, the families or the model.
        val flat = doc.toString()
        assertFalse(flat.contains("0123456789"))
        assertFalse(flat.contains(r.id))
        assertFalse(flat.contains("courier-fee"))
        assertFalse(flat.contains("ON_DEVICE"))
        assertFalse(flat.contains("NANO"))
    }

    @Test
    fun theSubmissionSpellsAskAndSettledAsTheContractDoes() {
        val ask =
            ReportRecord.create(result(verdict = Verdict.ASK, stage = Stage.SETTLED, source = IntakeSource.DEBRIEF), ReportChannel.CALL, redact)!!
        val doc = ask.submission(1)!!
        assertEquals("ASK", doc["verdict"])
        assertEquals("settled", doc["stage"])
        assertEquals("call", doc["channel"])
    }

    @Test
    fun submissionTextProblemsDistinguishBlankFromTooLong() {
        assertEquals(SubmissionTextProblem.BLANK, ReportRecord.submissionTextProblem(" \n\t"))
        assertEquals(SubmissionTextProblem.TOO_LONG, ReportRecord.submissionTextProblem("x".repeat(ReportRecord.MAX_SUBMISSION_TEXT + 1)))
        assertNull(ReportRecord.submissionTextProblem("x"))
        assertNull(ReportRecord.submissionTextProblem("x".repeat(ReportRecord.MAX_SUBMISSION_TEXT)))
    }

    @Test
    fun aTextOutsideTheContractLengthIsNotSubmittable() {
        val r = record()
        assertNull(r.copy(text = "x".repeat(ReportRecord.MAX_SUBMISSION_TEXT + 1)).submission(1))
        assertNotEquals(null, r.copy(text = "x".repeat(ReportRecord.MAX_SUBMISSION_TEXT)).submission(1))
        assertNull(r.copy(text = "").submission(1))
    }
}

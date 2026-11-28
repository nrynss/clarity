package app.clarity.android.verdict

import app.clarity.android.R
import app.clarity.android.allowlist.AllowlistedContact
import app.clarity.android.allowlist.TrustedContact
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.FirstTry
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.ModelRecord
import app.clarity.android.model.OnDeviceCheck
import app.clarity.android.report.ReportChannel
import app.clarity.ffi.Reason
import app.clarity.ffi.Rejection
import app.clarity.ffi.SenderKey
import app.clarity.ffi.Signals
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class VerdictPresentationTest {
    private val families =
        mapOf(
            "courier-fee" to FamilyText("Fake courier fee", "Couriers do not ask for fees by link.", "Do not pay; check on the courier's own site."),
        )
    private val look =
        Lookups(
            family = { families[it] },
            contacts = listOf(AllowlistedContact("Asha Nair", "+91 01234 56789")),
            trusted = TrustedContact("Ravi Menon", "0987654321"),
        )

    private fun provisional(floor: Verdict, matched: SenderKey? = null, families: List<String> = emptyList()) =
        Provisional(IntakeSource.PASTE, "a message", floor, Reason.CAUTION, families, null, matched)

    private fun result(
        verdict: Verdict,
        stage: Stage = Stage.NEEDS_MODEL,
        model: ModelRecord = ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.ON_DEVICE, model = AnsweringModel.NANO_V4_FAST),
        matched: SenderKey? = null,
        families: List<String> = emptyList(),
        signals: Signals? = null,
        floor: Verdict = Verdict.ASK,
    ) = IntakeResult(IntakeSource.PASTE, "a message", floor, verdict, stage, Reason.CAUTION, families, model, matched = matched, signals = signals)

    private fun done(r: IntakeResult) = VerdictPresentation.screen(VerdictState.Done(1, r), look)

    private fun checking(p: Provisional) = VerdictPresentation.screen(VerdictState.Checking(1, p, 0), look)

    // --- the wait: the floor is provisional, never a verdict ------------------------------------

    @Test
    fun theWaitIsNeverFinalNeverRealAndNeverGreen() {
        val floors =
            listOf(
                provisional(Verdict.REAL),
                provisional(Verdict.REAL, SenderKey.Header("ZEPHBK")),
                provisional(Verdict.REAL, SenderKey.Phone("0123456789")),
                provisional(Verdict.ASK),
                provisional(Verdict.FAKE, families = listOf("courier-fee")),
            )
        for (p in floors) {
            val s = checking(p)
            assertFalse("${p.floor}", s.final)
            assertEquals("${p.floor}", Tone.PENDING, s.tone)
            assertEquals("${p.floor}", R.string.verdict_checking_title, s.headline)
            assertTrue(s.waiting)
            assertEquals(Action.NONE, s.action)
            for (line in s.lines) {
                assertNotEquals(R.string.verdict_real, line.res)
                assertNotEquals(R.string.verdict_real_header, line.res)
                assertNotEquals(R.string.verdict_real_contact, line.res)
                assertNotEquals(R.string.verdict_real_checked, line.res)
            }
            assertTrue("the wait says it is not final", Line(R.string.verdict_checking_not_final) in s.lines)
        }
    }

    // --- T5.11: the wait says where the check runs, from the start-up model check -----------------

    private fun waiting(onDevice: OnDeviceCheck, floor: Verdict = Verdict.ASK) =
        VerdictPresentation.screen(VerdictState.Checking(1, provisional(floor), 0), look.copy(onDevice = onDevice))

    @Test
    fun theWaitSaysThisPhoneWhenAnOnDeviceModelIsAvailable() {
        val s = waiting(OnDeviceCheck.AVAILABLE)
        assertEquals(Line(R.string.verdict_chip_device_waiting), s.chip)
        assertEquals(Line(R.string.verdict_checking_on_phone), s.source)
    }

    @Test
    fun theWaitSaysTheCloudWhenBothOnDeviceModelsAreUnavailable() {
        for (floor in Verdict.entries) {
            val s = waiting(OnDeviceCheck.UNAVAILABLE, floor)
            assertEquals("$floor", Line(R.string.verdict_chip_cloud), s.chip)
            assertEquals("$floor", Line(R.string.verdict_checking_in_cloud), s.source)
            // Still a wait: the place it runs changes nothing about the floor's rules.
            assertFalse(s.final)
            assertEquals(Tone.PENDING, s.tone)
            assertTrue(Line(R.string.verdict_checking_not_final) in s.lines)
        }
    }

    @Test
    fun theWaitNamesNeitherPlaceBeforeTheCheckHasAnswered() {
        val s = waiting(OnDeviceCheck.UNKNOWN)
        assertNull("no chip names a place", s.chip)
        assertEquals(Line(R.string.verdict_checking_somewhere), s.source)
        // The default lookups are the not-known-yet state.
        assertEquals(s, checking(provisional(Verdict.ASK)))
    }

    @Test
    fun theWaitPlaceIsOnlyForTheWait() {
        // A finished check keeps its own source, whatever the start-up check said.
        for (onDevice in OnDeviceCheck.entries) {
            val cloud = result(Verdict.ASK, model = ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, model = AnsweringModel.CLOUD))
            val d = VerdictPresentation.screen(VerdictState.Done(1, cloud), look.copy(onDevice = onDevice))
            assertEquals("$onDevice", Line(R.string.verdict_chip_cloud), d.chip)
            assertEquals("$onDevice", Line(R.string.verdict_source_cloud), d.source)
        }
    }

    @Test
    fun aRealFloorIsShownAsSoFarOnly() {
        assertEquals(Line(R.string.verdict_so_far_nothing), checking(provisional(Verdict.REAL)).lines.first())
        assertEquals(
            Line(R.string.verdict_so_far_trusted, "ZEPHBK"),
            checking(provisional(Verdict.REAL, SenderKey.Header("ZEPHBK"))).lines.first(),
        )
        // A contact shows by name; the floor gives no family name either.
        val s = checking(provisional(Verdict.REAL, SenderKey.Phone("0123456789")))
        assertEquals(Line(R.string.verdict_so_far_trusted, "Asha Nair"), s.lines.first())
        assertNull(s.family)
    }

    @Test
    fun suspiciousFloorsSaySoFar() {
        assertEquals(Line(R.string.verdict_so_far_ask), checking(provisional(Verdict.ASK)).lines.first())
        val fake = checking(provisional(Verdict.FAKE, families = listOf("courier-fee")))
        assertEquals(Line(R.string.verdict_so_far_fake), fake.lines.first())
        assertEquals("Fake courier fee", fake.family)
    }

    @Test
    fun readingAndProblemsAreNotVerdicts() {
        val reading = VerdictPresentation.screen(VerdictState.Reading(1, IntakeSource.SHARED_IMAGE), look)
        assertFalse(reading.final)
        assertEquals(Tone.PENDING, reading.tone)
        for (outcome in listOf(IntakeOutcome.NoText, IntakeOutcome.Unsupported, IntakeOutcome.Unreadable("IOException"), IntakeOutcome.Failed("X"))) {
            val s = VerdictPresentation.screen(VerdictState.Problem(1, outcome), look)
            assertFalse(s.final)
            assertEquals(Tone.PROBLEM, s.tone)
            assertEquals(Action.BACK, s.action)
        }
        assertEquals(Line(R.string.intake_no_text), VerdictPresentation.screen(VerdictState.Problem(1, IntakeOutcome.NoText), look).lines.single())
        assertFalse(VerdictPresentation.screen(VerdictState.Idle, look).final)
    }

    // --- the verdicts --------------------------------------------------------------------------

    @Test
    fun eachVerdictHasItsWordToneAndAction() {
        val real = done(result(Verdict.REAL))
        assertEquals(R.string.verdict_real to Tone.REAL, real.headline to real.tone)
        assertEquals(Action.NONE, real.action)
        val fake = done(result(Verdict.FAKE))
        assertEquals(R.string.verdict_fake to Tone.FAKE, fake.headline to fake.tone)
        assertEquals(Action.BLOCK_AND_REPORT, fake.action)
        val ask = done(result(Verdict.ASK))
        assertEquals(R.string.verdict_ask to Tone.ASK, ask.headline to ask.tone)
        assertEquals(Action.FORWARD, ask.action)
        assertTrue(listOf(real, fake, ask).all { it.final && !it.waiting })
    }

    @Test
    fun realSaysWhichAllowlistEntryMatched() {
        assertEquals(Line(R.string.verdict_real_header, "ZEPHBK"), done(result(Verdict.REAL, matched = SenderKey.Header("ZEPHBK"))).lines.single())
        assertEquals(
            Line(R.string.verdict_real_contact, "Asha Nair", "+91 01234 56789"),
            done(result(Verdict.REAL, matched = SenderKey.Phone("0123456789"))).lines.single(),
        )
        assertEquals(Line(R.string.verdict_real_number, "0555555555"), done(result(Verdict.REAL, matched = SenderKey.Phone("0555555555"))).lines.single())
        assertEquals(Line(R.string.verdict_real_checked), done(result(Verdict.REAL)).lines.single())
    }

    @Test
    fun fakeNamesTheFamilyWithItsReasonAndAction() {
        val s = done(result(Verdict.FAKE, stage = Stage.SETTLED, model = ModelRecord.NOT_NEEDED, families = listOf("unknown-id", "courier-fee")))
        assertEquals("Fake courier fee", s.family)
        assertEquals(
            listOf(Line(R.string.verdict_plain, "Couriers do not ask for fees by link."), Line(R.string.verdict_plain, "Do not pay; check on the courier's own site.")),
            s.lines,
        )
        val raised = done(result(Verdict.FAKE))
        assertNull(raised.family)
        assertEquals(listOf(Line(R.string.verdict_fake_no_family), Line(R.string.verdict_fake_advice)), raised.lines)
    }

    @Test
    fun askExplainsAndForwardsToTheTrustedContact() {
        val s = done(result(Verdict.ASK, signals = Signals(money = true, otp = true, credentials = false, urgency = true, link = true, phoneNumber = false)))
        assertEquals(Line(R.string.verdict_ask_unknown), s.lines[0])
        assertEquals(
            Line(R.string.verdict_asks_for, listOf(Arg.Joined(listOf(R.string.verdict_asks_money, R.string.verdict_asks_otp, R.string.verdict_asks_urgency)))),
            s.lines[1],
        )
        assertEquals(Line(R.string.verdict_forward_to, "Ravi Menon"), s.forward)
        val alone = VerdictPresentation.screen(VerdictState.Done(1, result(Verdict.ASK)), look.copy(trusted = null))
        assertEquals(Line(R.string.verdict_forward_choose), alone.forward)
        assertEquals(listOf(Line(R.string.verdict_ask_unknown), Line(R.string.verdict_ask_advice)), alone.lines)
    }

    // --- where the verdict came from -----------------------------------------------------------

    @Test
    fun aSettledMessageWasTheSignatureScan() {
        val (chip, source) = VerdictPresentation.source(result(Verdict.FAKE, stage = Stage.SETTLED, model = ModelRecord.NOT_NEEDED))
        assertEquals(Line(R.string.verdict_chip_scan), chip)
        assertEquals(Line(R.string.verdict_source_scan), source)
    }

    @Test
    fun aModelAnswerNamesThePathAndTheModel() {
        val device = VerdictPresentation.source(result(Verdict.ASK))
        assertEquals(Line(R.string.verdict_chip_device, listOf(Arg.Res(R.string.verdict_model_nano4_fast))), device.first)
        assertEquals(Line(R.string.verdict_source_device, listOf(Arg.Res(R.string.verdict_model_nano4_fast))), device.second)

        val retried =
            ModelRecord(
                ModelOutcome.ACCEPTED,
                AnswerPath.ON_DEVICE,
                model = AnsweringModel.NANO_V3,
                retry = FirstTry(AnsweringModel.NANO_V4_FAST, ModelOutcome.REJECTED, Rejection.MALFORMED, null, 17_000),
            )
        val retry = VerdictPresentation.source(result(Verdict.ASK, model = retried))
        assertEquals(Line(R.string.verdict_chip_device, listOf(Arg.Res(R.string.verdict_model_nano3))), retry.first)
        assertEquals(
            Line(R.string.verdict_source_device_retry, listOf(Arg.Res(R.string.verdict_model_nano3), Arg.Res(R.string.verdict_model_nano4_fast))),
            retry.second,
        )

        val cloud = VerdictPresentation.source(result(Verdict.ASK, model = ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, model = AnsweringModel.CLOUD)))
        assertEquals(Line(R.string.verdict_chip_cloud) to Line(R.string.verdict_source_cloud), cloud)
    }

    @Test
    fun noModelAnswerIsLabelledAsSuch() {
        val expected =
            mapOf(
                ModelOutcome.NO_ANSWER to R.string.verdict_source_no_answer,
                ModelOutcome.REJECTED to R.string.verdict_source_rejected,
                ModelOutcome.BACKING_OFF to R.string.verdict_source_busy,
                ModelOutcome.NO_MODEL to R.string.verdict_source_no_model,
                ModelOutcome.NO_PROMPT to R.string.verdict_source_no_prompt,
            )
        for ((outcome, line) in expected) {
            // The final verdict core returned for no answer: an allowlisted floor of REAL stays REAL, labelled.
            for (verdict in Verdict.entries) {
                val s = done(result(verdict, model = ModelRecord(outcome), floor = verdict))
                assertTrue(s.final)
                assertEquals("$outcome", Line(R.string.verdict_chip_no_answer), s.chip)
                assertEquals("$outcome", Line(line), s.source)
            }
        }
    }

    // --- T5.3f: the kept floor says why the check could not finish -----------------------------

    @Test
    fun anIncompleteCheckExplainsWhyTheFloorWasKept() {
        for (verdict in Verdict.entries) {
            for (outcome in listOf(ModelOutcome.NO_ANSWER, ModelOutcome.REJECTED)) {
                val s = done(result(verdict, model = ModelRecord(outcome), floor = verdict))
                assertTrue("$verdict with $outcome is final", s.final)
                assertNotEquals("$verdict with $outcome is not pending", Tone.PENDING, s.tone)
                assertEquals("$verdict with $outcome", Line(R.string.verdict_incomplete_note), s.incompleteNote)
            }
        }
    }

    @Test
    fun aRealVerdictOrAModelAnswerHasNoIncompleteNote() {
        assertNull("a settled signature hit is a verdict, not a kept floor", done(result(Verdict.FAKE, stage = Stage.SETTLED, model = ModelRecord.NOT_NEEDED)).incompleteNote)
        for (outcome in listOf(ModelOutcome.ACCEPTED, ModelOutcome.NO_MODEL, ModelOutcome.NO_PROMPT, ModelOutcome.BACKING_OFF, ModelOutcome.NOT_NEEDED)) {
            assertNull("$outcome", done(result(Verdict.ASK, model = ModelRecord(outcome))).incompleteNote)
        }
    }

    @Test
    fun theNoteNeverAppearsBeforeTheModelHasHadItsChance() {
        for (floor in Verdict.entries) {
            assertNull("checking $floor", checking(provisional(floor)).incompleteNote)
        }
        assertNull(VerdictPresentation.screen(VerdictState.Reading(1, IntakeSource.PASTE), look).incompleteNote)
        assertNull(VerdictPresentation.screen(VerdictState.Problem(1, IntakeOutcome.Failed("X")), look).incompleteNote)
        assertNull(VerdictPresentation.screen(VerdictState.Idle, look).incompleteNote)
    }

    @Test
    fun theVerdictShownIsTheResultsNeverTheFloor() {
        // Floor REAL, the model raised it: the screen says FAKE.
        assertEquals(R.string.verdict_fake, done(result(Verdict.FAKE, floor = Verdict.REAL)).headline)
        assertEquals(R.string.verdict_ask, done(result(Verdict.ASK, floor = Verdict.REAL)).headline)
    }

    @Test
    fun everyModelHasAName() {
        for (m in AnsweringModel.entries) assertTrue(VerdictPresentation.modelName(m) != 0)
    }

    @Test
    fun everyChannelHasBlockSteps() {
        assertEquals(
            listOf(R.string.verdict_block_steps_sms, R.string.verdict_block_steps_chat, R.string.verdict_block_steps_call),
            ReportChannel.entries.map { VerdictPresentation.blockSteps(it) },
        )
    }

    @Test
    fun submitWithConsentIsOfferedOnlyForAnAskOrAnUnrecognisedVerdict() {
        assertTrue(done(result(Verdict.ASK)).submitWithConsent)
        assertTrue(done(result(Verdict.FAKE)).submitWithConsent)
        assertFalse("a known signature hit needs no submission", done(result(Verdict.FAKE, families = listOf("courier-fee"))).submitWithConsent)
        assertFalse("REAL is never submitted", done(result(Verdict.REAL)).submitWithConsent)
    }
}

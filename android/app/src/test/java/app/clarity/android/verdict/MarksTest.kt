package app.clarity.android.verdict

import app.clarity.android.R
import app.clarity.android.intake.IntakeOutcome
import app.clarity.android.intake.IntakeResult
import app.clarity.android.intake.IntakeSource
import app.clarity.android.intake.Provisional
import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.ModelRecord
import app.clarity.android.model.OnDeviceCheck
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MarksTest {
    private val look = Lookups()

    private fun done(verdict: Verdict, model: ModelRecord, stage: Stage = Stage.NEEDS_MODEL) =
        VerdictPresentation.screen(
            VerdictState.Done(1, IntakeResult(IntakeSource.PASTE, "a message", Verdict.ASK, verdict, stage, Reason.CAUTION, emptyList(), model)),
            look,
        )

    private val device = ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.ON_DEVICE, model = AnsweringModel.NANO_V4_FAST)

    @Test
    fun each_final_verdict_has_its_own_mark() {
        assertEquals(R.drawable.mark_real, Marks.verdict(done(Verdict.REAL, device).tone))
        assertEquals(R.drawable.mark_ask, Marks.verdict(done(Verdict.ASK, device).tone))
        assertEquals(R.drawable.mark_fake, Marks.verdict(done(Verdict.FAKE, device).tone))
        assertEquals(R.drawable.mark_problem, Marks.verdict(Tone.PROBLEM))
    }

    @Test
    fun a_screen_still_checking_wears_no_verdict_mark_whatever_its_floor() {
        for (floor in Verdict.entries) {
            val p = Provisional(IntakeSource.PASTE, "a message", floor, Reason.CAUTION, emptyList(), null, null)
            val screen = VerdictPresentation.screen(VerdictState.Checking(1, p, 0), look)
            assertNull("floor $floor", Marks.verdict(screen.tone))
        }
        assertNull(Marks.verdict(VerdictPresentation.screen(VerdictState.Reading(1, IntakeSource.PASTE), look).tone))
    }

    @Test
    fun the_source_mark_follows_the_chip() {
        val scan = done(Verdict.FAKE, ModelRecord(ModelOutcome.NOT_NEEDED, AnswerPath.NONE), Stage.SETTLED)
        assertEquals(R.drawable.source_scan, Marks.source(scan.chip))
        assertEquals(R.drawable.source_device, Marks.source(done(Verdict.ASK, device).chip))
        val cloud = done(Verdict.FAKE, ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, model = AnsweringModel.CLOUD))
        assertEquals(R.drawable.source_cloud, Marks.source(cloud.chip))
        val p = Provisional(IntakeSource.PASTE, "a message", Verdict.ASK, Reason.CAUTION, emptyList(), null, null)
        val waiting = { onDevice: OnDeviceCheck -> VerdictPresentation.screen(VerdictState.Checking(1, p, 0), Lookups(onDevice = onDevice)).chip }
        assertEquals(R.drawable.source_device, Marks.source(waiting(OnDeviceCheck.AVAILABLE)))
        assertEquals(R.drawable.source_cloud, Marks.source(waiting(OnDeviceCheck.UNAVAILABLE)))
        assertNull("a wait that names no place has no mark", Marks.source(waiting(OnDeviceCheck.UNKNOWN)))
    }

    @Test
    fun a_chip_that_names_no_source_has_no_mark() {
        val none = done(Verdict.ASK, ModelRecord(ModelOutcome.NO_ANSWER, AnswerPath.NONE))
        assertEquals(R.string.verdict_chip_no_answer, none.chip?.res)
        assertNull(Marks.source(none.chip))
        assertNull(Marks.source(null))
        assertNull(Marks.source(VerdictPresentation.screen(VerdictState.Done(1, IntakeResult(IntakeSource.PASTE, "a", Verdict.ASK, Verdict.ASK, Stage.NEEDS_MODEL, Reason.CAUTION, emptyList(), ModelRecord(ModelOutcome.NO_MODEL, AnswerPath.NONE))), look).chip))
    }

    @Test
    fun a_problem_screen_has_the_problem_mark() {
        val screen = VerdictPresentation.screen(VerdictState.Problem(1, IntakeOutcome.NoText), look)
        assertEquals(R.drawable.mark_problem, Marks.verdict(screen.tone))
    }
}

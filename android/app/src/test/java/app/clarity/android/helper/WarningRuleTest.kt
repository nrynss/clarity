package app.clarity.android.helper

import app.clarity.android.model.ModelOutcome
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

/** The warning each verdict gets: FAKE loud, ASK normal, REAL or nothing found silent, and "Tap to check" when the model could not answer. */
class WarningRuleTest {
    @Test
    fun aSettledVerdictIsShownAsItIs() {
        assertEquals(Warning.FAKE, WarningRule.of(Stage.SETTLED, Verdict.FAKE, Verdict.FAKE, ModelOutcome.NOT_NEEDED))
        assertEquals(Warning.ASK, WarningRule.of(Stage.SETTLED, Verdict.ASK, Verdict.ASK, ModelOutcome.NOT_NEEDED))
        assertEquals(Warning.NONE, WarningRule.of(Stage.SETTLED, Verdict.REAL, Verdict.REAL, ModelOutcome.NOT_NEEDED))
    }

    @Test
    fun aVerdictTheModelReachedIsShownAsItIs() {
        assertEquals(Warning.FAKE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.FAKE, ModelOutcome.ACCEPTED))
        assertEquals(Warning.ASK, WarningRule.of(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.ASK, ModelOutcome.ACCEPTED))
        assertEquals(Warning.NONE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.REAL, Verdict.REAL, ModelOutcome.ACCEPTED))
        // Core rejected the answer and kept the floor: that is core's verdict.
        assertEquals(Warning.ASK, WarningRule.of(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.ASK, ModelOutcome.REJECTED))
    }

    @Test
    fun whenTheModelCouldNotAnswerTheFloorDecides() {
        for (o in listOf(ModelOutcome.NO_ANSWER, ModelOutcome.BACKING_OFF, ModelOutcome.NO_MODEL, ModelOutcome.NO_PROMPT)) {
            // Something was found: tap to check it in the foreground.
            assertEquals(o.name, Warning.TAP_TO_CHECK, WarningRule.of(Stage.NEEDS_MODEL, Verdict.ASK, Verdict.ASK, o))
            // Nothing found (an unknown sender's plain message is ASK until a model checks it), or
            // a trusted sender's message: no notification.
            assertEquals(o.name, Warning.NONE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.REAL, Verdict.ASK, o))
            assertEquals(o.name, Warning.NONE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.REAL, Verdict.REAL, o))
            assertEquals(o.name, Warning.FAKE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.FAKE, Verdict.FAKE, o))
        }
    }

    @Test
    fun aSkippedModelLeavesTheFloorToDecide() {
        assertEquals(Warning.FAKE, WarningRule.skipped(Verdict.FAKE))
        assertEquals(Warning.TAP_TO_CHECK, WarningRule.skipped(Verdict.ASK))
        assertEquals(Warning.NONE, WarningRule.skipped(Verdict.REAL))
    }

    @Test
    fun aFakeAlwaysWarnsAndNothingTheScanFlaggedIsEverSilent() {
        // Every combination core can produce: the model only raises the floor, and a settled
        // message keeps it (Verdict's order is REAL, ASK, FAKE: rising suspicion).
        for (stage in Stage.entries) for (floor in Verdict.entries) for (verdict in Verdict.entries) for (o in ModelOutcome.entries) {
            if (verdict < floor || (stage == Stage.SETTLED && verdict != floor)) continue
            val w = WarningRule.of(stage, floor, verdict, o)
            val why = "$stage $floor $verdict $o"
            if (verdict == Verdict.FAKE || floor == Verdict.FAKE) assertEquals(why, Warning.FAKE, w)
            if (floor != Verdict.REAL) assertNotEquals(why, Warning.NONE, w)
            val answered = stage == Stage.SETTLED || o == ModelOutcome.ACCEPTED || o == ModelOutcome.REJECTED
            if (answered && verdict == Verdict.ASK) assertEquals(why, Warning.ASK, w)
        }
    }
}

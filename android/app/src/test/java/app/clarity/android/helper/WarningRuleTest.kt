package app.clarity.android.helper

import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * What the automatic scan's result gets (T5.7, "A bubble to ask"): a settled FAKE the urgent
 * warning and no bubble; warning signs that need the model a bubble (or "Tap to check" where
 * bubbles are off); no warning signs nothing.
 */
class WarningRuleTest {
    @Test
    fun aSettledFakeWarnsAtOnceWithNoBubble() {
        for (bubbles in listOf(true, false)) assertEquals(Warning.FAKE, WarningRule.of(Stage.SETTLED, Verdict.FAKE, bubbles))
    }

    @Test
    fun warningSignsThatNeedTheModelGetABubbleOrTapToCheckWhereBubblesAreOff() {
        assertEquals(Warning.BUBBLE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.ASK, bubblesOn = true))
        assertEquals(Warning.TAP_TO_CHECK, WarningRule.of(Stage.NEEDS_MODEL, Verdict.ASK, bubblesOn = false))
    }

    @Test
    fun aFakeFloorWarnsAtOnceSinceTheModelCanOnlyRaiseIt() {
        for (bubbles in listOf(true, false)) assertEquals(Warning.FAKE, WarningRule.of(Stage.NEEDS_MODEL, Verdict.FAKE, bubbles))
    }

    @Test
    fun noWarningSignsGetNothing() {
        for (stage in Stage.entries) for (bubbles in listOf(true, false)) {
            assertEquals("$stage $bubbles", Warning.NONE, WarningRule.of(stage, Verdict.REAL, bubbles))
        }
    }

    @Test
    fun aSettledAskGetsTheNormalNotification() {
        for (bubbles in listOf(true, false)) assertEquals(Warning.ASK, WarningRule.of(Stage.SETTLED, Verdict.ASK, bubbles))
    }

    @Test
    fun everyFloorAndStageIsCoveredAndOnlyAModelCaseBubbles() {
        for (stage in Stage.entries) for (floor in Verdict.entries) for (bubbles in listOf(true, false)) {
            val w = WarningRule.of(stage, floor, bubbles)
            val why = "$stage $floor $bubbles"
            if (w == Warning.BUBBLE || w == Warning.TAP_TO_CHECK) {
                assertEquals(why, Stage.NEEDS_MODEL, stage)
                assertEquals(why, Verdict.ASK, floor)
            }
            if (floor != Verdict.REAL) assert(w != Warning.NONE) { why }
        }
    }
}

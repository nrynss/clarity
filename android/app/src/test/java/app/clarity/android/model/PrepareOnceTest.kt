package app.clarity.android.model

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * The on-device preparation's per-process latch (issue #51). The first use of the engine in
 * a process can be a helper scan in the background, where `HybridVerdictModel.prepare`
 * returns "skipped (not in the foreground)". That run has not prepared anything, so it must
 * not spend the process's only attempt: the first foreground use has to be able to run it.
 * A run that did prepare keeps the latch.
 */
class PrepareOnceTest {
    @Test
    fun aSkippedRunCanBeStartedAgain() {
        val once = PrepareOnce()
        assertTrue(once.claim())
        once.finish(ran = false)
        assertTrue("a skipped run must hand the latch back", once.claim())
    }

    @Test
    fun aCompletedRunIsNotStartedAgain() {
        val once = PrepareOnce()
        assertTrue(once.claim())
        once.finish(ran = true)
        assertFalse(once.claim())
    }

    @Test
    fun aRunInFlightIsNotStartedTwice() {
        val once = PrepareOnce()
        assertTrue(once.claim())
        assertFalse(once.claim())
        once.finish(ran = true)
        assertFalse(once.claim())
    }

    @Test
    fun aClaimHandedBackByASkipStillGuardsTheNextRun() {
        val once = PrepareOnce()
        once.claim()
        once.finish(ran = false)
        assertTrue(once.claim())
        assertFalse(once.claim())
        once.finish(ran = true)
        assertFalse(once.claim())
    }
}

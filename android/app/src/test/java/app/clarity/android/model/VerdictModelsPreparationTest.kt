package app.clarity.android.model

import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test

/**
 * The production latch wiring (issue #51), not just [PrepareOnce] in isolation: a skipped
 * production run must hand the process's one attempt back, and a completed one must keep
 * it. [VerdictModels.prepareWork] stands in for the real check so the JVM can return the
 * background "skipped" line the foreground test produces on a phone.
 */
class VerdictModelsPreparationTest {
    private lateinit var original: suspend () -> String

    @Before
    fun freshProcess() {
        original = VerdictModels.prepareWork
        VerdictModels.resetPreparationForTest()
    }

    @After
    fun restore() {
        VerdictModels.prepareWork = original
        VerdictModels.resetPreparationForTest()
    }

    @Test
    fun aSkippedProductionPreparationHandsTheLatchBack() =
        runBlocking {
            val runs = AtomicInteger()
            VerdictModels.prepareWork = {
                runs.incrementAndGet()
                "on-device skipped (not in the foreground)"
            }
            withTimeout(5_000) {
                // Ask until the skipped run has completed once.
                while (runs.get() < 1) {
                    VerdictModels.prepareInBackground()
                    delay(5)
                }
                // The finished skip released the latch, so another ask must run again.
                while (runs.get() < 2) {
                    VerdictModels.prepareInBackground()
                    delay(10)
                }
            }
            assertEquals("a skipped production run must not spend the latch", 2, runs.get())
        }

    @Test
    fun aCompletedProductionPreparationKeepsTheLatch() =
        runBlocking {
            val runs = AtomicInteger()
            VerdictModels.prepareWork = {
                runs.incrementAndGet()
                "on-device first=stable setting=PREVIEW_FAST timeout_ms=90000 fast_status=- fast_model=- " +
                    "stable_status=AVAILABLE stable_model=- first_state=warmed-up"
            }
            withTimeout(5_000) {
                while (runs.get() < 1) {
                    VerdictModels.prepareInBackground()
                    delay(5)
                }
            }
            // Let finish(true) land, then every ask must be a no-op.
            delay(100)
            repeat(5) {
                VerdictModels.prepareInBackground()
                delay(10)
            }
            assertEquals("a completed production run must keep the latch", 1, runs.get())
        }
}

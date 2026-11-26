package app.clarity.android.reminder

import org.junit.Assert.assertEquals
import org.junit.Test

/** The `prepare` lines the check produces (HybridVerdictModel.prepare), read into four states. */
class ModelStatusTest {
    private fun line(first: String, fast: String, stable: String, state: String, tail: String = "") =
        "on-device first=$first setting=PREVIEW_FAST timeout_ms=90000 fast_status=$fast fast_model=- stable_status=$stable stable_model=- first_state=$state$tail"

    @Test
    fun noResultYetIsChecking() {
        assertEquals(ModelState.CHECKING, ModelStatus.parse("not run"))
        assertEquals(ModelState.CHECKING, ModelStatus.parse("on-device skipped (not in the foreground)"))
    }

    @Test
    fun aWarmedUpFirstModelIsReady() {
        assertEquals(ModelState.READY, ModelStatus.parse(line("stable", "-", "AVAILABLE", "warmed-up")))
        assertEquals(ModelState.READY, ModelStatus.parse(line("fast", "AVAILABLE", "AVAILABLE", "warmed-up", " stable=available")))
    }

    @Test
    fun aCompletedDownloadIsReady() {
        assertEquals(ModelState.READY, ModelStatus.parse(line("stable", "-", "DOWNLOADABLE", "download=DownloadCompleted")))
    }

    @Test
    fun aDownloadThatHasNotFinishedIsDownloading() {
        assertEquals(ModelState.DOWNLOADING, ModelStatus.parse(line("stable", "-", "DOWNLOADABLE", "download=DownloadStarted")))
        assertEquals(ModelState.DOWNLOADING, ModelStatus.parse(line("stable", "-", "DOWNLOADING", "-")))
    }

    @Test
    fun aFailedDownloadOrNoModelIsUnavailable() {
        assertEquals(ModelState.UNAVAILABLE, ModelStatus.parse(line("stable", "-", "DOWNLOADABLE", "download=DownloadFailed")))
        assertEquals(ModelState.UNAVAILABLE, ModelStatus.parse(line("stable", "-", "UNAVAILABLE", "-")))
        assertEquals(ModelState.UNAVAILABLE, ModelStatus.parse("on-device check failed: IllegalStateException"))
        assertEquals(ModelState.UNAVAILABLE, ModelStatus.parse("no model (Firebase not configured)"))
        assertEquals(ModelState.UNAVAILABLE, ModelStatus.parse("on-device no on-device extension in this build"))
    }

    @Test
    fun theFastModelsStatusDecidesWhenItWasTheFirstTry() {
        // Nano 4 Fast first; its own status is DOWNLOADING while the stable one is fine.
        assertEquals(
            ModelState.DOWNLOADING,
            ModelStatus.parse(line("fast", "DOWNLOADING", "AVAILABLE", "-", " stable=available")),
        )
    }
}

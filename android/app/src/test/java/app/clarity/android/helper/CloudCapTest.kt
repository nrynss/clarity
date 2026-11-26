package app.clarity.android.helper

import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.FirstTry
import app.clarity.android.model.ModelOutcome
import app.clarity.android.model.ModelRecord
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The daily cap on automatic checks that may reach the paid cloud model. */
class CloudCapTest {
    private class Memory : CapStore {
        var day = ""
        var count = 0

        override fun read() = day to count

        override fun write(day: String, count: Int) {
            this.day = day
            this.count = count
        }
    }

    @Test
    fun theCapIsTenADay() {
        assertEquals(10, CloudCap.MAX_AUTOMATIC_CLOUD_CHECKS_PER_DAY)
    }

    @Test
    fun checksAreAllowedUntilTheCapThenNotUntilTheNextDay() {
        val store = Memory()
        var today = "2026-11-26"
        val cap = CloudCap(store, { today }, limit = 3)
        repeat(3) {
            assertTrue(cap.allowed())
            cap.record(1)
        }
        assertFalse(cap.allowed())
        assertEquals(3, cap.used())
        today = "2026-11-27"
        assertTrue(cap.allowed())
        assertEquals(0, cap.used())
        cap.record(2)
        assertEquals("2026-11-27" to 2, store.read())
    }

    @Test
    fun nothingIsCountedForNoCall() {
        val store = Memory()
        val cap = CloudCap(store, { "2026-11-26" })
        cap.record(0)
        assertEquals("" to 0, store.read())
    }

    @Test
    fun callsThatCouldHaveReachedTheCloudAreCountedOnTheSafeSide() {
        assertEquals(0, CloudCap.cloudCalls(ModelRecord.NOT_NEEDED))
        assertEquals(0, CloudCap.cloudCalls(ModelRecord(ModelOutcome.BACKING_OFF)))
        assertEquals(0, CloudCap.cloudCalls(ModelRecord(ModelOutcome.NO_MODEL)))
        assertEquals(0, CloudCap.cloudCalls(ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.ON_DEVICE, model = AnsweringModel.NANO_V4_FAST)))
        assertEquals(1, CloudCap.cloudCalls(ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, model = AnsweringModel.CLOUD)))
        assertEquals(1, CloudCap.cloudCalls(ModelRecord(ModelOutcome.REJECTED, AnswerPath.CLOUD)))
        // A failure may have been a cloud try: counted.
        assertEquals(1, CloudCap.cloudCalls(ModelRecord(ModelOutcome.NO_ANSWER, failure = "UnknownException")))
        val cloudFirst = FirstTry(AnsweringModel.CLOUD, ModelOutcome.REJECTED, null, null, 10)
        assertEquals(2, CloudCap.cloudCalls(ModelRecord(ModelOutcome.ACCEPTED, AnswerPath.CLOUD, retry = cloudFirst)))
    }
}

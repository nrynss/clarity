package app.clarity.android.helper

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The listener's small JVM-testable guards; real notification/Bundle reads need Android. */
class HelperListenerTest {
    private class ForeignReadFailure(message: String) : RuntimeException(message)

    @Test
    fun connectingWhileEnabledScansEveryActiveNotification() {
        val seen = mutableListOf<String>()
        HelperListener.activeWhenEnabled(true, { listOf("older", "newer") }) { seen += it }
        assertEquals(listOf("older", "newer"), seen)
    }

    @Test
    fun connectingWhileOffReadsNoActiveNotificationContent() {
        var reads = 0
        var handled = 0
        HelperListener.activeWhenEnabled(false, { reads++; listOf("hidden") }) { handled++ }
        assertEquals(0, reads)
        assertEquals(0, handled)
    }

    @Test
    fun postingWhileOffReadsNothingAboutTheNotification() {
        var reads = 0
        var handled = 0
        HelperListener.whenEnabled(false, { reads++; "hidden package" }) { handled++ }
        assertEquals(0, reads)
        assertEquals(0, handled)
    }

    @Test
    fun categoryAndGroupFlagsRejectBeforeExtrasAreRead() {
        assertFalse(HelperListener.mayRead(category = "msg", groupSummary = true))
        assertFalse(HelperListener.mayRead(category = "email", groupSummary = false))
        assertFalse(HelperListener.mayRead(category = "progress", groupSummary = false))
        assertTrue(HelperListener.mayRead(category = "msg", groupSummary = false))
        assertTrue(HelperListener.mayRead(category = null, groupSummary = false))
    }

    @Test
    fun aThrowingForeignReaderIsSkippedAndLogsOnlyItsClassName() {
        val logs = mutableListOf<String>()
        val value =
            HelperListener.readSafely<Unit>(
                log = { logs += it },
                reader = { throw ForeignReadFailure("message text and sender must not be logged") },
            )
        assertNull(value)
        assertEquals(listOf("HELPER notification unreadable: ForeignReadFailure"), logs)
    }

    @Test
    fun aReadableNotificationIsReturned() {
        assertEquals("facts", HelperListener.readSafely { "facts" })
    }

    @Test
    fun aThrowingActiveNotificationReadIsSkipped() {
        var handled = 0
        HelperListener.activeWhenEnabled<String>(true, { throw ForeignReadFailure("foreign parcelable") }) { handled++ }
        assertEquals(0, handled)
    }
}

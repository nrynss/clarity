package app.clarity.android.helper

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** One check per message: updates, re-posts and repeats of the same message are skipped. */
class DedupeTest {
    private val m = Incoming("app.example.chat", null, "Your parcel is held, pay now", "Mira Example")

    @Test
    fun aMessageIsCheckedOnceAndItsRepeatsAreSkipped() {
        val d = Dedupe()
        assertNotNull(d.reserve(m))
        assertNull(d.reserve(m))
        assertNull(d.reserve(m.copy()))
    }

    @Test
    fun aRepeatInsideTheTimeWindowIsSkipped() {
        var now = 0L
        val d = Dedupe(now = { now }, keepMillis = 100)
        assertNotNull(d.reserve(m))
        now = 99
        assertNull(d.reserve(m))
    }

    @Test
    fun aRepeatAtTheEndOfTheTimeWindowIsFirstAgain() {
        var now = 0L
        val d = Dedupe(now = { now }, keepMillis = 100)
        assertNotNull(d.reserve(m))
        now = 100
        assertNotNull(d.reserve(m))
        now = 199
        assertNull(d.reserve(m))
    }

    @Test
    fun aForgottenMessageIsFirstAgain() {
        val d = Dedupe()
        val reservation = requireNotNull(d.reserve(m))
        d.forget(reservation)
        assertNotNull(d.reserve(m))
    }

    @Test
    fun anOldReservationCannotForgetANewerOneAfterExpiry() {
        var now = 0L
        val d = Dedupe(now = { now }, keepMillis = 100)
        val old = requireNotNull(d.reserve(m))
        now = 100
        val current = requireNotNull(d.reserve(m))

        d.forget(old)

        assertNull("the newer reservation must survive the old rollback", d.reserve(m))
        d.forget(current)
        assertNotNull(d.reserve(m))
    }

    @Test
    fun anOldReservationCannotForgetANewerOneAfterEviction() {
        val d = Dedupe(capacity = 1)
        val old = requireNotNull(d.reserve(m))
        assertNotNull(d.reserve(m.copy(text = "another message")))
        val current = requireNotNull(d.reserve(m))

        d.forget(old)

        assertNull("the newer reservation must survive the old rollback", d.reserve(m))
    }

    @Test
    fun anotherAppSenderOrTextIsAnotherMessage() {
        val d = Dedupe()
        assertNotNull(d.reserve(m))
        assertNotNull(d.reserve(m.copy(packageName = "app.example.sms")))
        assertNotNull(d.reserve(m.copy(sender = "AX-ZEPHBK-S")))
        assertNotNull(d.reserve(m.copy(displaySender = "Ravi Example")))
        assertNotNull(d.reserve(m.copy(text = "Your parcel is held, pay today")))
    }

    @Test
    fun partsCannotRunIntoEachOther() {
        assertNotEquals(Dedupe.key(Incoming("a", "bc", "d")), Dedupe.key(Incoming("a", "b", "cd")))
    }

    @Test
    fun theKeyIsAHashThatHoldsNoTextOfTheMessage() {
        val key = Dedupe.key(m)
        assertEquals(64, key.length)
        assertTrue(key.all { it in '0'..'9' || it in 'a'..'f' })
    }

    @Test
    fun onlyTheLastFewHundredMessagesAreRemembered() {
        val d = Dedupe(capacity = 2)
        val a = m.copy(text = "a")
        val b = m.copy(text = "b")
        val c = m.copy(text = "c")
        assertNotNull(d.reserve(a))
        assertNotNull(d.reserve(b))
        assertNotNull(d.reserve(c))
        assertNotNull(d.reserve(a))
        assertNull(d.reserve(c))
    }
}

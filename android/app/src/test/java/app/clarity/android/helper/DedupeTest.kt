package app.clarity.android.helper

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** One check per message: updates, re-posts and repeats of the same message are skipped. */
class DedupeTest {
    private val m = Incoming("app.example.chat", null, "Your parcel is held, pay now", "Mira Example")

    @Test
    fun aMessageIsCheckedOnceAndItsRepeatsAreSkipped() {
        val d = Dedupe()
        assertTrue(d.first(m))
        assertFalse(d.first(m))
        assertFalse(d.first(m.copy()))
    }

    @Test
    fun aRepeatInsideTheTimeWindowIsSkipped() {
        var now = 0L
        val d = Dedupe(now = { now }, keepMillis = 100)
        assertTrue(d.first(m))
        now = 99
        assertFalse(d.first(m))
    }

    @Test
    fun aRepeatAtTheEndOfTheTimeWindowIsFirstAgain() {
        var now = 0L
        val d = Dedupe(now = { now }, keepMillis = 100)
        assertTrue(d.first(m))
        now = 100
        assertTrue(d.first(m))
        now = 199
        assertFalse(d.first(m))
    }

    @Test
    fun aForgottenMessageIsFirstAgain() {
        val d = Dedupe()
        assertTrue(d.first(m))
        d.forget(m)
        assertTrue(d.first(m))
    }

    @Test
    fun anotherAppSenderOrTextIsAnotherMessage() {
        val d = Dedupe()
        assertTrue(d.first(m))
        assertTrue(d.first(m.copy(packageName = "app.example.sms")))
        assertTrue(d.first(m.copy(sender = "AX-ZEPHBK-S")))
        assertTrue(d.first(m.copy(displaySender = "Ravi Example")))
        assertTrue(d.first(m.copy(text = "Your parcel is held, pay today")))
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
        assertTrue(d.first(a))
        assertTrue(d.first(b))
        assertTrue(d.first(c))
        assertTrue(d.first(a))
        assertFalse(d.first(c))
    }
}

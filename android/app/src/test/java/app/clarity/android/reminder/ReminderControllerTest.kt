package app.clarity.android.reminder

import java.time.LocalDate
import java.time.ZoneId
import java.time.ZonedDateTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The reminder's decisions with fakes for the store, the queue and the notification: no real time. */
class ReminderControllerTest {
    private val zone = ZoneId.of("Europe/London")

    private fun at(day: Int, hour: Int, minute: Int = 0): ZonedDateTime = ZonedDateTime.of(2026, 3, day, hour, minute, 0, 0, zone)

    private class Store : ReminderStore {
        override var enabled = false
        override var lastOpened: LocalDate? = null
    }

    private class Queue : ReminderScheduler {
        var next: ZonedDateTime? = null
        var cancelled = false

        override fun scheduleAt(at: ZonedDateTime, now: ZonedDateTime) {
            next = at
        }

        override fun cancel() {
            next = null
            cancelled = true
        }
    }

    private class Bell : ReminderNotifier {
        var posted = 0
        var shown = false

        override fun post() {
            posted++
            shown = true
        }

        override fun clear() {
            shown = false
        }
    }

    private val store = Store()
    private val queue = Queue()
    private val bell = Bell()
    private val controller = ReminderController(store, queue, bell)

    @Test
    fun aDayWithoutAnOpenGivesTheFirstThenTheSecondThenTomorrowsFirst() {
        controller.enable(at(10, 7))
        assertEquals(at(10, 9), queue.next)

        controller.fire(at(10, 9))
        assertEquals(1, bell.posted)
        assertEquals(at(10, 17), queue.next)

        controller.fire(at(10, 17))
        assertEquals(2, bell.posted)
        assertEquals(at(11, 9), queue.next)
    }

    @Test
    fun anOpenBetweenTheTwoCancelsTheSecond() {
        controller.enable(at(10, 7))
        controller.fire(at(10, 9))
        assertTrue(bell.shown)

        assertTrue(controller.opened(at(10, 12)))
        assertFalse("the posted reminder is taken down", bell.shown)
        assertEquals(at(11, 9), queue.next)

        // Even if the 17:00 job were somehow still queued, it posts nothing.
        controller.fire(at(10, 17))
        assertEquals(1, bell.posted)
    }

    @Test
    fun aDayWithAnOpenBeforeTheFirstShowsNone() {
        controller.enable(at(10, 6))
        controller.opened(at(10, 8))
        assertEquals(at(11, 9), queue.next)
        controller.fire(at(10, 9))
        controller.fire(at(10, 17))
        assertEquals(0, bell.posted)
    }

    @Test
    fun onlyTheFirstOpenOfADayReschedules() {
        controller.enable(at(10, 6))
        assertTrue(controller.opened(at(10, 8)))
        queue.next = null
        assertFalse(controller.opened(at(10, 20)))
        assertNull("no second reschedule", queue.next)
    }

    @Test
    fun theDayRollsOverAtLocalMidnight() {
        controller.enable(at(10, 6))
        controller.opened(at(10, 23, 59))
        // 00:01 is a new day: not opened yet, so the day's reminders run.
        controller.fire(at(11, 9))
        assertEquals(1, bell.posted)
        assertEquals(at(11, 17), queue.next)
        assertTrue(controller.opened(at(11, 0, 1).plusHours(10)))
    }

    @Test
    fun switchingOnLateInTheDayWaitsForTomorrow() {
        controller.enable(at(10, 20))
        assertEquals(at(11, 9), queue.next)
    }

    @Test
    fun switchingOnBetweenTheSlotsTakesTheSecond() {
        controller.enable(at(10, 12))
        assertEquals(at(10, 17), queue.next)
    }

    @Test
    fun switchingOnAfterTodaysOpenWaitsForTomorrow() {
        controller.opened(at(10, 8))
        controller.enable(at(10, 8, 30))
        assertEquals(at(11, 9), queue.next)
    }

    @Test
    fun switchedOffNothingIsQueuedOrPosted() {
        controller.enable(at(10, 6))
        controller.disable()
        assertTrue(queue.cancelled)
        assertNull(queue.next)
        controller.fire(at(10, 9))
        assertEquals(0, bell.posted)
        controller.opened(at(11, 8))
        assertNull("opening while off queues nothing", queue.next)
    }

    @Test
    fun anOpenWhileOffIsStillRememberedForWhenItIsSwitchedOn() {
        controller.opened(at(10, 8))
        assertEquals(LocalDate.of(2026, 3, 10), store.lastOpened)
    }
}

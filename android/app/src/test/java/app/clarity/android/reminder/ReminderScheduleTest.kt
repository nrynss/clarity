package app.clarity.android.reminder

import java.time.LocalTime
import java.time.ZoneId
import java.time.ZonedDateTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReminderScheduleTest {
    private val zone = ZoneId.of("Europe/London")

    private fun at(month: Int, day: Int, hour: Int, minute: Int = 0): ZonedDateTime = ZonedDateTime.of(2026, month, day, hour, minute, 0, 0, zone)

    @Test
    fun theConstantsAreMorningAndEightHoursLater() {
        assertEquals(LocalTime.of(9, 0), ReminderSchedule.FIRST)
        assertEquals(LocalTime.of(17, 0), ReminderSchedule.SECOND)
    }

    @Test
    fun theFirstFiringPostsAndQueuesTheSecond() {
        val fired = ReminderSchedule.onFire(at(3, 10, 9, 2), openedToday = false)
        assertTrue(fired.notify)
        assertEquals(at(3, 10, 17), fired.next)
    }

    @Test
    fun theSecondFiringPostsAndQueuesTomorrow() {
        val fired = ReminderSchedule.onFire(at(3, 10, 17, 1), openedToday = false)
        assertTrue(fired.notify)
        assertEquals(at(3, 11, 9), fired.next)
    }

    @Test
    fun aJobThatRunsJustAfterMidnightSkipsAndQueuesTheSameDaysMorning() {
        // The 17:00 job of the day before came due after a power-off and ran at 00:20:
        // posting then would be the night's reminder and would drop the morning one.
        val fired = ReminderSchedule.onFire(at(3, 11, 0, 20), openedToday = false)
        assertFalse(fired.notify)
        assertEquals(at(3, 11, 9), fired.next)
    }

    @Test
    fun aJobThatRunsAtTheLastMinuteBeforeTheMorningSlotStillSkips() {
        val fired = ReminderSchedule.onFire(at(3, 11, 8, 59), openedToday = false)
        assertFalse(fired.notify)
        assertEquals(at(3, 11, 9), fired.next)
    }

    @Test
    fun theMorningSlotItselfStillPostsAndQueuesTheSecond() {
        val fired = ReminderSchedule.onFire(at(3, 11, 9), openedToday = false)
        assertTrue(fired.notify)
        assertEquals(at(3, 11, 17), fired.next)
    }

    @Test
    fun aFirstReminderThatRunsTooCloseToTheSecondSkipsIt() {
        assertEquals(at(3, 11, 9), ReminderSchedule.onFire(at(3, 10, 16, 45), false).next)
        assertEquals(at(3, 10, 17), ReminderSchedule.onFire(at(3, 10, 16, 30), false).next)
    }

    @Test
    fun aFiringOnADayWithAnOpenPostsNothing() {
        val fired = ReminderSchedule.onFire(at(3, 10, 17), openedToday = true)
        assertFalse(fired.notify)
        assertEquals(at(3, 11, 9), fired.next)
    }

    @Test
    fun theEndOfAMonthAndAYearRollOver() {
        assertEquals(ZonedDateTime.of(2027, 1, 1, 9, 0, 0, 0, zone), ReminderSchedule.tomorrowFirst(ZonedDateTime.of(2026, 12, 31, 23, 59, 0, 0, zone)))
    }

    @Test
    fun theSlotsStayAtLocalTimeAcrossTheSpringClockChange() {
        // Europe/London springs forward on 2026-03-29: 09:00 is still 09:00 local.
        val next = ReminderSchedule.tomorrowFirst(at(3, 28, 17))
        assertEquals(LocalTime.of(9, 0), next.toLocalTime())
        // 18:00 to 09:00 is 15 hours on a normal night, 14 on the night an hour is lost.
        assertEquals(java.time.Duration.ofHours(14), java.time.Duration.between(at(3, 28, 18), next))
    }

    @Test
    fun switchingOnAtTheExactSlotTakesTheNextOne() {
        assertEquals(at(3, 10, 17), ReminderSchedule.nextFromNow(at(3, 10, 9), openedToday = false))
        assertEquals(at(3, 11, 9), ReminderSchedule.nextFromNow(at(3, 10, 17), openedToday = false))
    }
}

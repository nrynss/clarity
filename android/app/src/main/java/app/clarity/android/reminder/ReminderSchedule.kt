package app.clarity.android.reminder

import java.time.Duration
import java.time.LocalTime
import java.time.ZonedDateTime

/**
 * When the daily reminder fires. Pure date arithmetic: no clock, no Android, so the JVM
 * tests pin the day boundary and the second-reminder rule without waiting for real time.
 *
 * The user's decision (T5.9): one reminder a day, in the morning, and a second one later the
 * same day if the app has still not been opened; none on a day the app was opened. All times
 * are the phone's local time, taken from the zone of the `now` that is passed in, so a change
 * of time zone or daylight saving simply moves the next slot.
 */
object ReminderSchedule {
    /** The first reminder: 09:00 local time. */
    val FIRST: LocalTime = LocalTime.of(9, 0)

    /** The second reminder follows the first by this long: 17:00 local time. */
    val SECOND_AFTER: Duration = Duration.ofHours(8)

    /** The second reminder's time of day, derived from [FIRST] and [SECOND_AFTER]. */
    val SECOND: LocalTime = FIRST.plus(SECOND_AFTER)

    /**
     * A reminder that runs late (the phone was off, or Doze held it) leaves the second one
     * at least this far away; closer than this, the second is skipped for the day.
     */
    val MIN_GAP: Duration = Duration.ofMinutes(30)

    /** What to do when a scheduled reminder runs. */
    data class Fired(val notify: Boolean, val next: ZonedDateTime)

    /** The first reminder of the day after [now]'s day. */
    fun tomorrowFirst(now: ZonedDateTime): ZonedDateTime =
        now.toLocalDate().plusDays(1).atTime(FIRST).atZone(now.zone)

    /**
     * The next time to remind when reminders are switched on at [now] (or the schedule is
     * rebuilt): the next of today's two slots that is still ahead, unless the app was
     * already opened today, and otherwise the first reminder tomorrow.
     */
    fun nextFromNow(now: ZonedDateTime, openedToday: Boolean): ZonedDateTime {
        if (!openedToday) {
            val day = now.toLocalDate()
            for (slot in listOf(FIRST, SECOND)) {
                val at = day.atTime(slot).atZone(now.zone)
                if (at.isAfter(now)) return at
            }
        }
        return tomorrowFirst(now)
    }

    /** The app was opened at [now]: today has no more reminders; the next is tomorrow's first. */
    fun nextAfterOpen(now: ZonedDateTime): ZonedDateTime = tomorrowFirst(now)

    /**
     * A reminder came due at [now]. A job that first runs before today's first slot (the
     * phone was off, or the system held it past midnight) is stale: posting then would put
     * the day's first reminder in the night and skip the morning one, so it posts nothing
     * and queues this day's first slot. Otherwise it posts only when the app was not opened
     * today; the next one is today's second slot when the first has just run and that slot
     * is still at least [MIN_GAP] away, otherwise tomorrow's first.
     */
    fun onFire(now: ZonedDateTime, openedToday: Boolean): Fired {
        if (openedToday) return Fired(false, tomorrowFirst(now))
        val first = now.toLocalDate().atTime(FIRST).atZone(now.zone)
        if (now.isBefore(first)) return Fired(false, first)
        val second = now.toLocalDate().atTime(SECOND).atZone(now.zone)
        val next = if (!now.plus(MIN_GAP).isAfter(second)) second else tomorrowFirst(now)
        return Fired(true, next)
    }
}

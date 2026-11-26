package app.clarity.android.reminder

import java.time.LocalDate
import java.time.ZonedDateTime

/** What the reminder remembers between runs. */
interface ReminderStore {
    var enabled: Boolean

    /** The last local date the app was opened, or null if never. */
    var lastOpened: LocalDate?
}

/** Where the next reminder is queued (WorkManager in the app, a fake in tests). */
interface ReminderScheduler {
    fun scheduleAt(at: ZonedDateTime, now: ZonedDateTime)

    fun cancel()
}

/** The notification itself. */
interface ReminderNotifier {
    fun post()

    fun clear()
}

/**
 * The reminder's decisions, with every outside thing behind a seam: the store, the queue and
 * the notification. Every method takes `now`, so no test waits on real time.
 *
 * "Opened today" is the phone's local date of the last time any Clarity screen came to the
 * front; the day rolls over at local midnight.
 */
class ReminderController(
    private val store: ReminderStore,
    private val scheduler: ReminderScheduler,
    private val notifier: ReminderNotifier,
    private val log: (String) -> Unit = {},
) {
    private fun openedToday(now: ZonedDateTime): Boolean = store.lastOpened == now.toLocalDate()

    /** The user turned reminders on. */
    fun enable(now: ZonedDateTime) {
        store.enabled = true
        val next = ReminderSchedule.nextFromNow(now, openedToday(now))
        log("on; next=$next")
        scheduler.scheduleAt(next, now)
    }

    /** The user turned reminders off. */
    fun disable() {
        store.enabled = false
        log("off")
        scheduler.cancel()
        notifier.clear()
    }

    /**
     * A Clarity screen came to the front. Returns true on the first open of a local day.
     * That open cancels the rest of today's reminders and takes the posted one down.
     */
    fun opened(now: ZonedDateTime): Boolean {
        if (openedToday(now)) return false
        store.lastOpened = now.toLocalDate()
        notifier.clear()
        log("first open of ${now.toLocalDate()}; enabled=${store.enabled}")
        if (store.enabled) scheduler.scheduleAt(ReminderSchedule.nextAfterOpen(now), now)
        return true
    }

    /** A queued reminder came due. */
    fun fire(now: ZonedDateTime) {
        if (!store.enabled) return
        val fired = ReminderSchedule.onFire(now, openedToday(now))
        log("fired at $now notify=${fired.notify} next=${fired.next}")
        if (fired.notify) notifier.post()
        scheduler.scheduleAt(fired.next, now)
    }
}

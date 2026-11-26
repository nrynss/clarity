package app.clarity.android.reminder

import android.content.Context
import android.util.Log
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.time.Duration
import java.time.ZonedDateTime

/**
 * The queue behind [ReminderScheduler]: one unique one-time job, replaced each time the next
 * reminder moves. A chain of one-time jobs (not a periodic one) because the second reminder
 * is a different time of day from the first. WorkManager keeps the job across reboots and app
 * updates; its timing is "about then", which suits a reminder.
 */
class WorkReminderScheduler(private val context: Context) : ReminderScheduler {
    override fun scheduleAt(at: ZonedDateTime, now: ZonedDateTime) {
        val delay = Duration.between(now, at).coerceAtLeast(Duration.ZERO)
        val request = OneTimeWorkRequestBuilder<ReminderWorker>().setInitialDelay(delay).build()
        WorkManager.getInstance(context).enqueueUniqueWork(NAME, ExistingWorkPolicy.REPLACE, request)
    }

    override fun cancel() {
        WorkManager.getInstance(context).cancelUniqueWork(NAME)
    }

    companion object {
        const val NAME = "clarity-daily-reminder"
    }
}

/** Runs when a reminder comes due: hands the moment to the controller. */
class ReminderWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
    override fun doWork(): Result {
        Reminders.controller(applicationContext).fire(ZonedDateTime.now())
        return Result.success()
    }
}

/** The app's one controller, built from the real store, queue and notification. */
object Reminders {
    fun controller(context: Context): ReminderController {
        val app = context.applicationContext
        return ReminderController(ReminderPrefs(app), WorkReminderScheduler(app), ReminderNotification(app)) { Log.i(ReminderOpenTracker.TAG, "REMINDER $it") }
    }
}

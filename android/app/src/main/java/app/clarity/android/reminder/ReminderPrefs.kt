package app.clarity.android.reminder

import android.content.Context
import java.time.LocalDate

/**
 * The reminder's two facts in private preferences: the on/off switch and the last day the
 * app was opened (a date, nothing else). Reminders are off until the user turns them on.
 */
class ReminderPrefs(context: Context) : ReminderStore {
    private val prefs = context.applicationContext.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    override var enabled: Boolean
        get() = prefs.getBoolean(ENABLED, DEFAULT_ENABLED)
        set(value) = prefs.edit().putBoolean(ENABLED, value).apply()

    override var lastOpened: LocalDate?
        get() = prefs.getString(LAST_OPENED, null)?.let { runCatching { LocalDate.parse(it) }.getOrNull() }
        set(value) = prefs.edit().putString(LAST_OPENED, value?.toString()).apply()

    companion object {
        const val FILE = "clarity_reminder"
        private const val ENABLED = "enabled"
        private const val LAST_OPENED = "last_opened"

        /** The switch's starting state: off, so nothing is posted before the user says yes. */
        const val DEFAULT_ENABLED = false
    }
}

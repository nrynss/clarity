package app.clarity.android.reminder

import android.app.Activity
import android.app.Application
import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.net.Uri
import android.os.Bundle
import android.util.Log
import app.clarity.android.definitions.Definitions
import app.clarity.android.definitions.DefinitionsRefresh
import com.google.firebase.FirebaseApp
import java.time.ZonedDateTime
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch

/**
 * Counts an open: any Clarity screen coming to the front (the home screen, a shared message,
 * a tap on the reminder). Registered from a provider so it needs no edit to the Application
 * class. A process woken only for the reminder's job shows no screen, so it counts as nothing.
 *
 * A first open of a local day, and a tap on the reminder, also ask for a fresh definitions
 * fetch, because the process may have been alive since before the day's pack or the tap and
 * the start-up fetch is long past.
 */
class ReminderOpenTracker(private val app: Application) : Application.ActivityLifecycleCallbacks {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    override fun onActivityStarted(activity: Activity) {
        try {
            val controller = Reminders.controller(app)
            val firstOpen = controller.opened(ZonedDateTime.now())
            val intent = activity.intent
            val fromReminder = intent != null && intent.getBooleanExtra(ReminderNotification.EXTRA_FROM_REMINDER, false)
            if (intent != null && fromReminder) intent.removeExtra(ReminderNotification.EXTRA_FROM_REMINDER)
            if (DefinitionsRefresh.wanted(firstOpen, fromReminder)) {
                FirebaseApp.getApps(app).firstOrNull()?.let { firebase ->
                    Log.i(TAG, "REMINDER definitions refresh first_open=$firstOpen from_reminder=$fromReminder")
                    scope.launch { Definitions.refresh(firebase) }
                }
            }
        } catch (e: Exception) {
            Log.w(TAG, "REMINDER open not recorded: ${e.javaClass.simpleName}")
        }
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit

    override fun onActivityResumed(activity: Activity) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivityStopped(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit

    companion object {
        const val TAG = "ClarityReminder"
    }
}

/** Installs [ReminderOpenTracker] when the process starts. Not exported; serves no data. */
class ReminderOpenInstaller : ContentProvider() {
    override fun onCreate(): Boolean {
        (context?.applicationContext as? Application)?.registerActivityLifecycleCallbacks(ReminderOpenTracker(context!!.applicationContext as Application))
        return true
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null

    override fun getType(uri: Uri): String? = null

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?): Int = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?): Int = 0
}

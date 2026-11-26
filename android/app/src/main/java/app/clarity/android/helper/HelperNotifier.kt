package app.clarity.android.helper

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import app.clarity.android.R
import app.clarity.android.intake.IntakeResult
import app.clarity.android.verdict.Families
import app.clarity.android.verdict.FamilyCatalog

/**
 * The messages the helper has warned about, in memory only, so a tap on a warning can open its
 * verdict (or check it) without the text ever being put in a notification or an intent. Holds the
 * last [CAPACITY]; when the process has gone, a tap finds nothing and says so.
 */
object HelperInbox {
    const val CAPACITY = 20

    class Entry(val id: Int, val message: Incoming, val result: IntakeResult?)

    private val entries = object : LinkedHashMap<Int, Entry>(CAPACITY, 0.75f, false) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Int, Entry>?): Boolean = size > CAPACITY
    }
    private var next = 1

    @Synchronized
    fun put(message: Incoming, result: IntakeResult?): Entry = Entry(next++, message, result).also { entries[it.id] = it }

    @Synchronized
    fun take(id: Int): Entry? = entries.remove(id)

    @Synchronized
    fun clear() = entries.clear()
}

/**
 * Posts the helper's notifications. None carries the message's text; the warning names the scam
 * family and, off the lock screen, the sender and the app the message came in, which are already
 * on the phone's own notification. The lock screen shows only the public version.
 */
object HelperNotifier {
    const val CHANNEL_FAKE = "helper_fake"
    const val CHANNEL_ASK = "helper_ask"
    const val CHANNEL_CHECK = "helper_check"
    const val CHANNEL_WORKING = "helper_working"
    const val WORKING_ID = 1

    fun channels(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_FAKE, context.getString(R.string.helper_channel_fake), NotificationManager.IMPORTANCE_HIGH),
                NotificationChannel(CHANNEL_ASK, context.getString(R.string.helper_channel_ask), NotificationManager.IMPORTANCE_DEFAULT),
                NotificationChannel(CHANNEL_CHECK, context.getString(R.string.helper_channel_check), NotificationManager.IMPORTANCE_LOW),
                NotificationChannel(CHANNEL_WORKING, context.getString(R.string.helper_channel_working), NotificationManager.IMPORTANCE_MIN),
            ),
        )
    }

    /** Whether the app may post notifications at all (Android 13+ asks; earlier, the user's switch). */
    fun canPost(context: Context): Boolean {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            context.checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        return context.getSystemService(NotificationManager::class.java).areNotificationsEnabled()
    }

    /** Posts the warning for [decision], if it has one. Returns whether one was posted. */
    fun post(context: Context, message: Incoming, decision: HelperDecision): Boolean {
        if (decision.warning == Warning.NONE || !canPost(context)) return false
        channels(context)
        // A "Tap to check" message is checked again in the foreground on the tap, not shown at its floor.
        val entry = HelperInbox.put(message, if (decision.warning == Warning.TAP_TO_CHECK) null else decision.result)
        val (channel, title, body) =
            when (decision.warning) {
                Warning.FAKE ->
                    Triple(CHANNEL_FAKE, context.getString(R.string.helper_fake_title), fakeBody(context, decision))
                Warning.ASK ->
                    Triple(CHANNEL_ASK, context.getString(R.string.helper_ask_title), context.getString(R.string.helper_ask_body))
                Warning.TAP_TO_CHECK ->
                    Triple(CHANNEL_CHECK, context.getString(R.string.helper_check_title), context.getString(R.string.helper_check_body))
                Warning.NONE -> return false
            }
        val where = whereFrom(context, message)
        val open =
            PendingIntent.getActivity(
                context,
                entry.id,
                Intent(context, HelperOpenActivity::class.java)
                    .putExtra(HelperOpenActivity.EXTRA_ENTRY, entry.id)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        val public =
            Notification.Builder(context, channel)
                .setSmallIcon(R.drawable.helper_notification)
                .setContentTitle(title)
                .setContentText(context.getString(R.string.helper_public_body))
                .build()
        val n =
            Notification.Builder(context, channel)
                .setSmallIcon(R.drawable.helper_notification)
                .setColor(context.getColor(colorOf(decision.warning)))
                .setContentTitle(title)
                .setContentText(body)
                .setStyle(Notification.BigTextStyle().bigText(body))
                .setSubText(where)
                .setCategory(if (decision.warning == Warning.FAKE) Notification.CATEGORY_ALARM else Notification.CATEGORY_RECOMMENDATION)
                .setVisibility(Notification.VISIBILITY_PRIVATE)
                .setPublicVersion(public)
                .setContentIntent(open)
                .setAutoCancel(true)
                .setOnlyAlertOnce(true)
                .build()
        context.getSystemService(NotificationManager::class.java).notify(TAG, entry.id, n)
        return true
    }

    fun cancel(context: Context, id: Int) = context.getSystemService(NotificationManager::class.java).cancel(TAG, id)

    /** The "checking a message" notification a short foreground service must show. */
    fun working(context: Context): Notification {
        channels(context)
        return Notification.Builder(context, CHANNEL_WORKING)
            .setSmallIcon(R.drawable.helper_notification)
            .setContentTitle(context.getString(R.string.helper_working))
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .build()
    }

    private fun fakeBody(context: Context, d: HelperDecision): String {
        val catalog = Families.current(context)
        val name = d.families.firstNotNullOfOrNull { catalog.lookup(it, FamilyCatalog.ENGLISH)?.name }
        return if (name == null) context.getString(R.string.helper_fake_body) else context.getString(R.string.helper_fake_body_family, name)
    }

    /** "From <sender> in <app>", or what of it is known; shown only where the phone already shows the message. */
    private fun whereFrom(context: Context, m: Incoming): String? {
        val app = appLabel(context, m.packageName)
        return when {
            m.sender != null && app != null -> context.getString(R.string.helper_from_in, m.sender, app)
            m.sender != null -> context.getString(R.string.helper_from, m.sender)
            app != null -> context.getString(R.string.helper_in, app)
            else -> null
        }
    }

    fun appLabel(context: Context, pkg: String): String? =
        try {
            val pm = context.packageManager
            pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString()
        } catch (e: PackageManager.NameNotFoundException) {
            null
        }

    private fun colorOf(w: Warning): Int =
        when (w) {
            Warning.FAKE -> R.color.clarity_fake
            Warning.ASK -> R.color.clarity_ask
            else -> R.color.clarity_brand
        }

    private const val TAG = "clarity-helper"
}

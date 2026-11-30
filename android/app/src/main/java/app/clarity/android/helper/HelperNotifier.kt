package app.clarity.android.helper

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Person
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon
import android.os.Build
import androidx.annotation.RequiresApi
import app.clarity.android.R
import app.clarity.android.verdict.Families
import app.clarity.android.verdict.FamilyCatalog

/**
 * Posts the helper's notifications. None carries the message's text; a warning names the scam
 * family and, off the lock screen, the sender and the app the message came in, which are already
 * on the phone's own notification. The lock screen shows only the public version.
 *
 * A message with warning signs that needs the model is offered as a bubble ("Check this message
 * for scams?"), a conversation notification on a long-lived dynamic shortcut with
 * `BubbleMetadata` (Android 11+). The shortcut's label is generic and its intent carries only an
 * id; the message stays in [HelperInbox]. Where bubbles are off for Clarity, the quiet "Tap to
 * check this message" is posted instead.
 */
object HelperNotifier {
    const val CHANNEL_FAKE = "helper_fake"
    const val CHANNEL_ASK = "helper_ask"
    const val CHANNEL_BUBBLE = "helper_bubble"
    const val CHANNEL_CHECK = "helper_check"
    private const val TAG = "clarity-helper"
    private const val SHORTCUT_PREFIX = "helper-check-"

    fun channels(context: Context) {
        val nm = context.getSystemService(NotificationManager::class.java)
        nm.createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_FAKE, context.getString(R.string.helper_channel_fake), NotificationManager.IMPORTANCE_HIGH),
                NotificationChannel(CHANNEL_ASK, context.getString(R.string.helper_channel_ask), NotificationManager.IMPORTANCE_DEFAULT),
                NotificationChannel(CHANNEL_BUBBLE, context.getString(R.string.helper_channel_bubble), NotificationManager.IMPORTANCE_DEFAULT).apply {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) setAllowBubbles(true)
                },
                NotificationChannel(CHANNEL_CHECK, context.getString(R.string.helper_channel_check), NotificationManager.IMPORTANCE_LOW),
            ),
        )
        HelperInbox.evicted = { id -> removeShortcut(context.applicationContext, id) }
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

    /**
     * Whether a helper bubble would show as a bubble: Android 11+, bubbles on for the phone and
     * "All conversations can bubble" for Clarity. "Selected conversations" is off for the helper,
     * since each message is a new conversation nobody has selected yet. The bubble channel's own
     * switch is not read: `canBubble()` is false both when the user turned it off and when it
     * simply follows the app (measured on the API 36 emulator), and a bubble notification the
     * phone does not bubble still shows in the shade, where its tap runs the same check.
     */
    fun bubblesOn(context: Context): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
        val nm = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            return nm.areBubblesEnabled() && nm.bubblePreference == NotificationManager.BUBBLE_PREFERENCE_ALL
        }
        return nm.areBubblesAllowed()
    }

    /** Clarity's bubble preference, for the log and the home screen: `all`, `selected`, `none`, or `-` before Android 12. */
    fun bubblePreferenceName(context: Context): String {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return "-"
        return when (context.getSystemService(NotificationManager::class.java).bubblePreference) {
            NotificationManager.BUBBLE_PREFERENCE_ALL -> "all"
            NotificationManager.BUBBLE_PREFERENCE_SELECTED -> "selected"
            else -> "none"
        }
    }

    /** Posts what [decision] calls for, if anything. Returns whether something was posted. */
    fun post(context: Context, message: Incoming, decision: HelperDecision): Boolean {
        if (decision.warning == Warning.NONE || !canPost(context)) return false
        channels(context)
        val entry = HelperInbox.put(message, decision.result)
        val where = whereFrom(context, message)
        val n =
            when (decision.warning) {
                Warning.FAKE ->
                    warning(context, entry.id, CHANNEL_FAKE, R.color.clarity_fake, context.getString(R.string.helper_fake_title), fakeBody(context, decision), where)
                        .setCategory(Notification.CATEGORY_ALARM)
                Warning.ASK ->
                    warning(context, entry.id, CHANNEL_ASK, R.color.clarity_ask, context.getString(R.string.helper_ask_title), context.getString(R.string.helper_ask_body), where)
                Warning.TAP_TO_CHECK ->
                    warning(context, entry.id, CHANNEL_CHECK, R.color.clarity_brand, context.getString(R.string.helper_check_title), context.getString(R.string.helper_check_body), where)
                Warning.BUBBLE ->
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                        bubble(context, entry.id, where)
                    } else {
                        warning(context, entry.id, CHANNEL_CHECK, R.color.clarity_brand, context.getString(R.string.helper_check_title), context.getString(R.string.helper_check_body), where)
                    }
                Warning.NONE -> return false
            }
        context.getSystemService(NotificationManager::class.java).notify(TAG, entry.id, n.build())
        return true
    }

    fun cancel(context: Context, id: Int) = context.getSystemService(NotificationManager::class.java).cancel(TAG, id)

    /** Removes every helper bubble shortcut (the helper was turned off). */
    fun removeAllShortcuts(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        val sm = context.getSystemService(ShortcutManager::class.java)
        val ids = sm.dynamicShortcuts.map { it.id }.filter { it.startsWith(SHORTCUT_PREFIX) }
        if (ids.isNotEmpty()) sm.removeLongLivedShortcuts(ids)
    }

    private fun removeShortcut(context: Context, id: Int) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
        context.getSystemService(ShortcutManager::class.java).removeLongLivedShortcuts(listOf(SHORTCUT_PREFIX + id))
    }

    private fun openIntent(context: Context, id: Int): PendingIntent =
        PendingIntent.getActivity(
            context,
            id,
            Intent(context, HelperOpenActivity::class.java).putExtra(HelperOpenActivity.EXTRA_ENTRY, id).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

    private fun warning(context: Context, id: Int, channel: String, color: Int, title: String, body: String, where: String?): Notification.Builder {
        val public =
            Notification.Builder(context, channel)
                .setSmallIcon(R.drawable.helper_notification)
                .setContentTitle(title)
                .setContentText(context.getString(R.string.helper_public_body))
                .build()
        return Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.helper_notification)
            .setColor(context.getColor(color))
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(Notification.BigTextStyle().bigText(body))
            .setSubText(where)
            .setCategory(Notification.CATEGORY_RECOMMENDATION)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(public)
            .setContentIntent(openIntent(context, id))
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
    }

    /**
     * The bubble: Clarity, as a conversation, asking "Check this message for scams?". Expanding it
     * opens [HelperBubbleActivity] in the bubble (the shortcut's intent); dismissing it runs nothing.
     * Tapping the notification itself, where it shows in the shade, runs the check in the
     * foreground as "Tap to check" does.
     */
    @RequiresApi(Build.VERSION_CODES.R)
    private fun bubble(context: Context, id: Int, where: String?): Notification.Builder {
        val icon = Icon.createWithResource(context, R.mipmap.ic_launcher)
        val clarity = Person.Builder().setName(context.getString(R.string.helper_bubble_person)).setKey("clarity-helper").setIcon(icon).setImportant(true).build()
        val shortcutId = SHORTCUT_PREFIX + id
        val shortcut =
            ShortcutInfo.Builder(context, shortcutId)
                .setShortLabel(context.getString(R.string.helper_bubble_label))
                .setLongLived(true)
                .setIcon(icon)
                .setPerson(clarity)
                .setIntent(
                    Intent(context, HelperBubbleActivity::class.java)
                        .setAction(Intent.ACTION_VIEW)
                        .putExtra(HelperOpenActivity.EXTRA_ENTRY, id),
                )
                .build()
        context.getSystemService(ShortcutManager::class.java).pushDynamicShortcut(shortcut)
        val ask = context.getString(R.string.helper_bubble_ask)
        val style =
            Notification.MessagingStyle(clarity)
                .setConversationTitle(where ?: context.getString(R.string.helper_bubble_label))
                .addMessage(Notification.MessagingStyle.Message(ask, System.currentTimeMillis(), clarity))
        val meta =
            Notification.BubbleMetadata.Builder(shortcutId)
                .setDesiredHeight(BUBBLE_HEIGHT_DP)
                .setAutoExpandBubble(false)
                .setSuppressNotification(false)
                .build()
        return Notification.Builder(context, CHANNEL_BUBBLE)
            .setSmallIcon(R.drawable.helper_notification)
            .setColor(context.getColor(R.color.clarity_ask))
            .setContentTitle(ask)
            .setShortcutId(shortcutId)
            .setStyle(style)
            .setBubbleMetadata(meta)
            .setCategory(Notification.CATEGORY_MESSAGE)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setContentIntent(openIntent(context, id))
            .setOnlyAlertOnce(true)
    }

    private const val BUBBLE_HEIGHT_DP = 440

    private fun fakeBody(context: Context, d: HelperDecision): String {
        val catalog = Families.current(context)
        val name = d.families.firstNotNullOfOrNull { catalog.lookup(it, FamilyCatalog.ENGLISH)?.name }
        return if (name == null) context.getString(R.string.helper_fake_body) else context.getString(R.string.helper_fake_body_family, name)
    }

    /** "From <sender> in <app>", or what of it is known; shown only where the phone already shows the message. */
    fun whereFrom(context: Context, m: Incoming): String? {
        val app = appLabel(context, m.packageName)
        return when {
            m.displaySender != null && app != null -> context.getString(R.string.helper_from_in, m.displaySender, app)
            m.displaySender != null -> context.getString(R.string.helper_from, m.displaySender)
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
}

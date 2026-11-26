package app.clarity.android.reminder

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import app.clarity.android.MainActivity
import app.clarity.android.R

/**
 * The reminder notification: normal priority, its own channel (so it can be silenced in the
 * phone's settings), and a tap that opens the home screen, which is what fetches new
 * definitions. Nothing here carries a message or a name.
 */
class ReminderNotification(private val context: Context) : ReminderNotifier {
    private val manager = context.getSystemService(NotificationManager::class.java)

    override fun post() {
        // Without the permission (never asked, or taken away later) there is nothing to post.
        if (!manager.areNotificationsEnabled()) return
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, context.getString(R.string.reminder_channel), NotificationManager.IMPORTANCE_DEFAULT).apply {
                description = context.getString(R.string.reminder_channel_description)
            },
        )
        val open =
            PendingIntent.getActivity(
                context,
                0,
                Intent(context, MainActivity::class.java)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
                    .putExtra(EXTRA_FROM_REMINDER, true),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
        manager.notify(
            ID,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.notify_reminder)
                .setContentTitle(context.getString(R.string.reminder_title))
                .setContentText(context.getString(R.string.reminder_text))
                .setContentIntent(open)
                .setAutoCancel(true)
                .setCategory(Notification.CATEGORY_REMINDER)
                .build(),
        )
    }

    override fun clear() {
        manager.cancel(ID)
    }

    companion object {
        const val CHANNEL = "daily_reminder"
        const val ID = 5900

        /** Set on the tap's intent: the home screen was opened from the reminder. */
        const val EXTRA_FROM_REMINDER = "from_reminder"
    }
}

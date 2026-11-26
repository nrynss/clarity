package app.clarity.android.helper

import android.app.ActivityManager
import android.app.Notification
import android.content.ComponentName
import android.content.Context
import android.os.Bundle
import android.os.Parcelable
import android.os.SystemClock
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import android.util.Log
import androidx.core.app.NotificationCompat
import app.clarity.android.intake.CoreTextEngine
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * The helper (T5.7): a notification listener that checks each new message notification from a
 * messaging app the user left on, with the same engine path as a shared message, and warns when
 * one looks like a scam. Bound by the system only after the user grants notification access;
 * with the helper off it reads nothing and asks the system to unbind it.
 */
class HelperListener : NotificationListenerService() {
    override fun onListenerConnected() {
        if (!HelperSettings.of(this).enabled) {
            Log.i(TAG, "HELPER connected while off; unbinding")
            requestUnbind()
            return
        }
        live = this
        Log.i(TAG, "HELPER connected")
    }

    override fun onListenerDisconnected() {
        if (live === this) live = null
        Log.i(TAG, "HELPER disconnected")
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        // Off means off: nothing about the notification is read, not even its app.
        val settings = HelperSettings.of(this)
        if (!settings.enabled) return
        val pkg = sbn.packageName
        if (pkg == packageName) return
        val n = sbn.notification ?: return
        val facts = factsOf(this, pkg, n)
        if (facts.isGroupSummary || !HelperFilter.isMessaging(facts)) return
        settings.sawApp(pkg)
        if (!HelperFilter.accepts(facts, packageName, settings::appOn)) return
        val message = HelperFilter.newest(facts) ?: return
        if (!HelperWork.dedupe.first(message)) {
            Log.i(TAG, "HELPER repeat skipped")
            return
        }
        HelperWork.submit(applicationContext, message)
    }

    companion object {
        const val TAG = "ClarityHelper"

        @Volatile
        private var live: HelperListener? = null

        /** The helper was turned off: stop the check in progress and ask the system to unbind the listener. */
        fun stopAll() {
            HelperWork.cancelAll()
            live?.let {
                live = null
                it.requestUnbind()
            }
        }

        fun component(context: Context) = ComponentName(context, HelperListener::class.java)

        /** Reads what the helper needs from a notification: its category and its messages, as plain values. */
        fun factsOf(context: Context, pkg: String, n: Notification): NotificationFacts {
            val extras: Bundle = n.extras ?: Bundle.EMPTY
            val summary = (n.flags and Notification.FLAG_GROUP_SUMMARY) != 0
            val template = extras.getString(Notification.EXTRA_TEMPLATE)
            val styled = template == MESSAGING_TEMPLATE
            if (!styled) {
                return NotificationFacts(
                    packageName = pkg,
                    category = n.category,
                    isGroupSummary = summary,
                    messagingStyle = false,
                    title = extras.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
                    text = (extras.getCharSequence(Notification.EXTRA_BIG_TEXT) ?: extras.getCharSequence(Notification.EXTRA_TEXT))?.toString(),
                )
            }
            val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(n)
            val messages =
                style?.messages.orEmpty().map { m ->
                    val person = m.person
                    FactMessage(
                        text = m.text?.toString(),
                        sender = person?.name?.toString(),
                        // In a MessagingStyle a message with no sender is the phone's own user; some
                        // apps name the user instead, by the same person key.
                        fromSelf = person == null || (person.key != null && person.key == style?.user?.key),
                        time = m.timestamp,
                    )
                }
            return NotificationFacts(
                packageName = pkg,
                category = n.category,
                isGroupSummary = summary,
                messagingStyle = true,
                messages = messages,
                conversationTitle = style?.conversationTitle?.toString(),
                isGroupConversation = style?.isGroupConversation == true,
            )
        }

        private const val MESSAGING_TEMPLATE = "android.app.Notification\$MessagingStyle"

        /** The process's importance, for the measurement log line only. */
        fun importance(): Int {
            val info = ActivityManager.RunningAppProcessInfo()
            ActivityManager.getMyMemoryState(info)
            return info.importance
        }
    }
}

/**
 * The helper's checks, one at a time so a burst of messages cannot fan out into parallel model
 * calls. Lives as long as the process; holds no message beyond the check in progress and the
 * in-memory [HelperInbox].
 */
object HelperWork {
    val dedupe = Dedupe()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val lock = Mutex()

    fun submit(context: Context, message: Incoming) {
        scope.launch {
            lock.withLock { run(context, message) }
        }
    }

    /** Cancels every check queued or in progress (the helper was turned off). */
    fun cancelAll() {
        scope.coroutineContext[Job]?.children?.forEach { it.cancel() }
    }

    private suspend fun run(context: Context, message: Incoming) {
        val settings = HelperSettings.of(context)
        if (!settings.enabled) return
        val t0 = SystemClock.elapsedRealtime()
        var keptAlive = "none"
        val checker = HelperChecker(CoreTextEngine, settings.cap())
        try {
            val decision =
                checker.check(message) {
                    keptAlive = HelperKeepAlive.start(context)
                }
            // Turned off while the model ran: nothing is posted.
            val posted = settings.enabled && HelperNotifier.post(context, message, decision)
            Log.i(
                HelperListener.TAG,
                "HELPER stage=${decision.stage ?: "-"} floor=${decision.floor ?: "-"} final=${decision.verdict ?: "-"} " +
                    "warning=${decision.warning} posted=$posted by=${HelperChecker.answeredBy(decision)} " +
                    "keepalive=$keptAlive importance=${HelperListener.importance()} " +
                    "cloud_calls=${decision.cloudCalls} cloud_today=${settings.cap().used()}/${CloudCap.MAX_AUTOMATIC_CLOUD_CHECKS_PER_DAY} " +
                    "ms=${SystemClock.elapsedRealtime() - t0}",
            )
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            Log.w(HelperListener.TAG, "HELPER check failed: ${e.javaClass.simpleName}")
        } finally {
            HelperKeepAlive.stop(context)
        }
    }
}

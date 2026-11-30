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
 * The helper (T5.7): a notification listener that scans each new message notification from a
 * messaging app the user left on, with the same engine path as a shared message, and warns when
 * one looks like a scam or offers a bubble to check one with warning signs. Bound by the system only after the user grants notification access;
 * with the helper off it reads nothing and asks the system to unbind it.
 */
class HelperListener : NotificationListenerService() {
    override fun onListenerConnected() {
        val settings = HelperSettings.of(this)
        if (!settings.enabled) {
            Log.i(TAG, "HELPER connected while off; unbinding")
            requestUnbind()
            return
        }
        live = this
        Log.i(TAG, "HELPER connected")
        activeWhenEnabled(settings.enabled, { activeNotifications?.toList().orEmpty() }) { processStatus(settings, it) }
    }

    override fun onListenerDisconnected() {
        if (live === this) live = null
        Log.i(TAG, "HELPER disconnected")
    }

    override fun onNotificationPosted(sbn: StatusBarNotification) {
        val settings = HelperSettings.of(this)
        // Off means off: nothing about the notification is read, not even its app.
        whenEnabled(settings.enabled, { sbn }) { processStatus(settings, it) }
    }

    private fun processStatus(settings: HelperSettings, sbn: StatusBarNotification) {
        if (!settings.enabled) return
        val pkg = sbn.packageName
        if (pkg == packageName) return
        val notification = sbn.notification ?: return
        processNotification(settings, pkg, notification)
    }

    private fun processNotification(settings: HelperSettings, pkg: String, notification: Notification) {
        if (!settings.enabled) return
        if (!mayRead(notification.category, (notification.flags and Notification.FLAG_GROUP_SUMMARY) != 0)) return
        val facts = readSafely { factsOf(this, pkg, notification) } ?: return
        if (!HelperFilter.isMessaging(facts)) return
        settings.sawApp(pkg)
        if (!HelperFilter.accepts(facts, packageName, settings::appOn)) return
        for (message in HelperFilter.incoming(facts)) {
            val reservation = HelperWork.dedupe.reserve(message)
            if (reservation == null) {
                Log.i(TAG, "HELPER repeat skipped")
                continue
            }
            HelperWork.submit(applicationContext, message, reservation)
        }
    }

    companion object {
        const val TAG = "ClarityHelper"

        /** Off means off: the notification-reading lambda is never entered. */
        internal inline fun <T> whenEnabled(enabled: Boolean, read: () -> T, onRead: (T) -> Unit) {
            if (!enabled) return
            onRead(read())
        }

        /** Reads the active shade only while enabled; one foreign read failure skips the batch. */
        internal fun <T> activeWhenEnabled(enabled: Boolean, readActive: () -> List<T>, onActive: (T) -> Unit) {
            if (!enabled) return
            val active = readSafely(reader = readActive) ?: return
            active.forEach(onActive)
        }

        /** Category and group flags are safe to read before a foreign notification's extras. */
        internal fun mayRead(category: String?, groupSummary: Boolean): Boolean =
            !groupSummary && (category == null || category == HelperFilter.CATEGORY_MESSAGE)

        /** A foreign Bundle/Parcelable read can throw; skip it and log only the exception class. */
        internal fun <T> readSafely(log: (String) -> Unit = { Log.w(TAG, it) }, reader: () -> T): T? =
            try {
                reader()
            } catch (e: RuntimeException) {
                log("HELPER notification unreadable: ${e.javaClass.simpleName}")
                null
            }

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
 * The helper's automatic scans, one at a time. Lives as long as the process; holds no message
 * beyond the scan in progress and the in-memory [HelperInbox]. It never asks the model.
 */
object HelperWork {
    val dedupe = Dedupe()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val lock = Mutex()

    internal data class Completed(val decision: HelperDecision, val posted: Boolean, val bubbles: Boolean)

    fun submit(context: Context, message: Incoming, reservation: Dedupe.Reservation) {
        submit(scope, dedupe, reservation) { run(context, message, reservation) }
    }

    /** The serialized work, with generation-safe failure/cancellation rollback; tests supply their own scope and dedupe. */
    internal fun submit(
        scope: CoroutineScope,
        dedupe: Dedupe,
        reservation: Dedupe.Reservation,
        work: suspend () -> Unit,
    ): Job =
        scope.launch {
            try {
                lock.withLock { work() }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                dedupe.forget(reservation)
                Log.w(HelperListener.TAG, "HELPER check failed: ${e.javaClass.simpleName}")
            }
        }.also { job ->
            // A job cancelled before its coroutine starts never enters the catch above.
            job.invokeOnCompletion { cause -> if (cause is CancellationException) dedupe.forget(reservation) }
        }

    /** Cancels every check queued or in progress (the helper was turned off). */
    fun cancelAll() {
        scope.coroutineContext[Job]?.children?.forEach { it.cancel() }
    }

    private suspend fun run(context: Context, message: Incoming, reservation: Dedupe.Reservation) {
        val settings = HelperSettings.of(context)
        val t0 = SystemClock.elapsedRealtime()
        val done =
            perform(
                dedupe = dedupe,
                reservation = reservation,
                enabled = { settings.enabled },
                bubblesOn = { HelperNotifier.bubblesOn(context) },
                scan = { bubbles -> HelperChecker(CoreTextEngine).scan(message, bubbles) },
                post = { decision -> HelperNotifier.post(context, message, decision) },
            ) ?: return
        Log.i(
            HelperListener.TAG,
            "HELPER stage=${done.decision.stage ?: "-"} floor=${done.decision.floor ?: "-"} reason=${done.decision.reason ?: "-"} warning=${done.decision.warning} " +
                "posted=${done.posted} bubbles=${done.bubbles} bubble_pref=${HelperNotifier.bubblePreferenceName(context)} importance=${HelperListener.importance()} ms=${SystemClock.elapsedRealtime() - t0}",
        )
    }

    /** A scan remembers its message only if it finished and every required notification was posted. */
    internal suspend fun perform(
        dedupe: Dedupe,
        reservation: Dedupe.Reservation,
        enabled: () -> Boolean,
        bubblesOn: () -> Boolean,
        scan: suspend (Boolean) -> HelperDecision,
        post: (HelperDecision) -> Boolean,
    ): Completed? {
        if (!enabled()) {
            dedupe.forget(reservation)
            return null
        }
        val bubbles = bubblesOn()
        if (!enabled()) {
            dedupe.forget(reservation)
            return null
        }
        val decision = scan(bubbles)
        if (!enabled()) {
            dedupe.forget(reservation)
            return null
        }
        val needsPost = decision.warning != Warning.NONE
        val posted = needsPost && post(decision)
        if (needsPost && !posted) dedupe.forget(reservation)
        return Completed(decision, posted, bubbles)
    }
}

package app.clarity.android.helper

import app.clarity.android.model.AnswerPath
import app.clarity.android.model.AnsweringModel
import app.clarity.android.model.ModelRecord
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.security.MessageDigest

/**
 * The helper's pure rules (T5.7): which notifications it reads, what it takes from one, when a
 * message counts as already seen, what the scan's result gets (a warning, a bubble or nothing)
 * and how many bubble checks may use the paid cloud model in a day without a second tap. Nothing here touches Android, so all of it is tested
 * on the JVM; [HelperListener] turns a real notification into [NotificationFacts] and back.
 */

/** One message of a `MessagingStyle` notification, as plain values. [fromSelf]: the phone's own user wrote it. */
data class FactMessage(val text: String?, val sender: String?, val fromSelf: Boolean, val time: Long)

/**
 * What the helper may read of one posted notification, as plain values. Built only after the
 * helper is on and the app is allowed; the listener never keeps it.
 */
data class NotificationFacts(
    val packageName: String,
    val category: String?,
    val isGroupSummary: Boolean,
    /** Whether the notification carries a `MessagingStyle` (its template extra). */
    val messagingStyle: Boolean,
    val messages: List<FactMessage> = emptyList(),
    val conversationTitle: String? = null,
    val isGroupConversation: Boolean = false,
    /** The notification's own title and text, for a `MESSAGE` notification with no messaging style. */
    val title: String? = null,
    val text: String? = null,
)

/** The newest incoming message of a notification: its text and who sent it (null when the notification does not say). */
data class Incoming(val packageName: String, val sender: String?, val text: String)

object HelperFilter {
    /** `Notification.CATEGORY_MESSAGE`. */
    const val CATEGORY_MESSAGE = "msg"

    /** Whether a notification comes from a messaging source: category `MESSAGE` or a `MessagingStyle`. */
    fun isMessaging(f: NotificationFacts): Boolean = f.messagingStyle || f.category == CATEGORY_MESSAGE

    /**
     * Whether the helper reads this notification at all: never Clarity's own, never a group
     * summary (its messages arrive in the conversation's own notification), only a messaging
     * source, and only from an app the user has left on.
     */
    fun accepts(f: NotificationFacts, ownPackage: String, appOn: (String) -> Boolean): Boolean =
        f.packageName != ownPackage && !f.isGroupSummary && isMessaging(f) && appOn(f.packageName)

    /**
     * The newest message someone else sent, or null when there is none to check. In a
     * `MessagingStyle` it is the latest message by time (the later one on a tie) that the
     * phone's user did not write; its sender is the message's own sender, else, in a one-to-one
     * conversation, the conversation title. A plain `MESSAGE` notification gives its text and
     * its title as the sender.
     */
    fun newest(f: NotificationFacts): Incoming? {
        if (f.messagingStyle) {
            val latest =
                f.messages.withIndex()
                    .maxWithOrNull(compareBy<IndexedValue<FactMessage>>({ it.value.time }, { it.index }))
                    ?.value ?: return null
            if (latest.fromSelf) return null
            val text = latest.text?.trim()?.takeIf { it.isNotEmpty() } ?: return null
            val sender =
                latest.sender?.trim()?.takeIf { it.isNotEmpty() }
                    ?: f.conversationTitle?.trim()?.takeIf { it.isNotEmpty() && !f.isGroupConversation }
            return Incoming(f.packageName, sender, text)
        }
        if (f.category != CATEGORY_MESSAGE) return null
        val text = f.text?.trim()?.takeIf { it.isNotEmpty() } ?: return null
        return Incoming(f.packageName, f.title?.trim()?.takeIf { it.isNotEmpty() }, text)
    }
}

/**
 * One check per message: an app re-posts a conversation's notification for every new message,
 * update and group change, so a message is known by a hash of its app, sender and text, held in
 * memory only (the last [capacity] messages) and never written anywhere.
 */
class Dedupe(private val capacity: Int = DEFAULT_CAPACITY) {
    private val seen = object : LinkedHashMap<String, Unit>(capacity, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Unit>?): Boolean = size > capacity
    }

    /** True the first time a message is offered, false for every repeat while it is remembered. */
    @Synchronized
    fun first(message: Incoming): Boolean = seen.put(key(message), Unit) == null

    companion object {
        const val DEFAULT_CAPACITY = 256

        /** The message's key: SHA-256 over the app, the sender and the text, each length-prefixed so no two messages share one. */
        fun key(m: Incoming): String {
            val digest = MessageDigest.getInstance("SHA-256")
            for (part in listOf(m.packageName, m.sender.orEmpty(), m.text)) {
                val bytes = part.toByteArray(Charsets.UTF_8)
                digest.update("${bytes.size}:".toByteArray(Charsets.UTF_8))
                digest.update(bytes)
            }
            return digest.digest().joinToString("") { "%02x".format(it) }
        }
    }
}

/** What the helper posts about one message. */
enum class Warning {
    /** A high-priority warning naming the scam family; tapping opens the verdict screen. */
    FAKE,

    /** A normal notification: the scan settled on ASK; tapping opens the verdict screen. */
    ASK,

    /** A bubble, "Check this message for scams?": expanding it runs the model check in the bubble. */
    BUBBLE,

    /** The quiet "Tap to check this message", where bubbles are off for Clarity: the tap runs the check in the foreground. */
    TAP_TO_CHECK,

    /** Nothing: the scan found no warning signs, or settled on REAL. */
    NONE,
}

object WarningRule {
    /**
     * What to post after the automatic scan, which is all the helper runs on its own (the model
     * runs only when the user asks, in the bubble or from "Tap to check"). A settled message's
     * verdict is its floor: FAKE warns at once, ASK gets a normal notification, REAL nothing. A
     * message the engine routes to the model: a FAKE floor can only finalize to FAKE (the model
     * only raises a verdict), so it warns at once with no bubble; an ASK floor means the scan saw
     * warning signs, so the user is offered the check, in a bubble when [bubblesOn], else as the
     * quiet "Tap to check"; a REAL floor (no warning signs, or a trusted sender's message asking
     * for nothing) gets nothing. No verdict is decided here, only what to post.
     */
    fun of(stage: Stage, floor: Verdict, bubblesOn: Boolean): Warning =
        when {
            floor == Verdict.FAKE -> Warning.FAKE
            floor == Verdict.REAL -> Warning.NONE
            stage == Stage.SETTLED -> Warning.ASK
            bubblesOn -> Warning.BUBBLE
            else -> Warning.TAP_TO_CHECK
        }
}

/** Where the cap's count lives: a day and a number, nothing about any message. */
interface CapStore {
    fun read(): Pair<String, Int>

    fun write(day: String, count: Int)
}

/**
 * The daily guard on model checks started from the helper (the bubble), which may reach the paid
 * cloud model (about US$0.004 each at list). The helper makes no model call on its own; this
 * caps what casual bubble taps can spend. Before a bubble check, [allowed] says whether one more
 * may run today without asking; after it, [record] counts the calls that could have reached the
 * cloud ([cloudCalls]). Past the cap the bubble asks the user to confirm ("Check anyway"). The
 * day rolls over at local midnight.
 */
class CloudCap(private val store: CapStore, private val today: () -> String, private val limit: Int = MAX_BUBBLE_CLOUD_CHECKS_PER_DAY) {
    @Synchronized
    fun allowed(): Boolean = used() < limit

    @Synchronized
    fun used(): Int {
        val (day, count) = store.read()
        return if (day == today()) count else 0
    }

    @Synchronized
    fun record(calls: Int) {
        if (calls <= 0) return
        store.write(today(), used() + calls)
    }

    companion object {
        /**
         * At most 10 cloud-capable checks a day start from a bubble without a second tap: about
         * US$0.04 a day at list price (T8.8 measured US$0.004362 for one call). A constant,
         * documented in the T5.7 notes and `android/README.md`.
         */
        const val MAX_BUBBLE_CLOUD_CHECKS_PER_DAY = 10

        /**
         * How many calls of one check could have reached the cloud, counted on the safe side: an
         * asked model that did not answer on this phone counts one (a failure may have been a
         * cloud try), and a first try the cloud answered counts one more.
         */
        fun cloudCalls(r: ModelRecord): Int {
            var n = 0
            if (r.asked && r.path != AnswerPath.ON_DEVICE) n++
            if (r.retry?.model == AnsweringModel.CLOUD) n++
            return n
        }
    }
}

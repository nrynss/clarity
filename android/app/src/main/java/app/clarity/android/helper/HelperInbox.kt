package app.clarity.android.helper

import app.clarity.android.intake.IntakeResult

/**
 * The messages the helper has posted about, in memory only, so a tap or a bubble can open the
 * verdict or run the check without the text ever being put in a notification, an intent or a
 * shortcut. Holds the last [CAPACITY]; [evicted] hears each one that falls out (its bubble
 * shortcut is removed). When the process has gone, a tap finds nothing and says so.
 */
object HelperInbox {
    const val CAPACITY = 20

    class Entry(val id: Int, val message: Incoming, val result: IntakeResult?) {
        /** The `VerdictSession` run the bubble started for this message, or 0 before it starts one. */
        @Volatile
        var run: Long = 0
    }

    @Volatile
    var evicted: (Int) -> Unit = {}

    private val entries = object : LinkedHashMap<Int, Entry>(CAPACITY, 0.75f, false) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<Int, Entry>?): Boolean =
            (size > CAPACITY).also { if (it && eldest != null) evicted(eldest.key) }
    }
    private var next = 1

    @Synchronized
    fun put(message: Incoming, result: IntakeResult?): Entry = Entry(next++, message, result).also { entries[it.id] = it }

    /** The entry, kept: a bubble can be collapsed and expanded again. */
    @Synchronized
    fun peek(id: Int): Entry? = entries[id]

    /** The entry, removed: a tap on a notification uses it once. */
    @Synchronized
    fun take(id: Int): Entry? = entries.remove(id)

    @Synchronized
    fun ids(): List<Int> = entries.keys.toList()

    @Synchronized
    fun clear() = entries.clear()
}

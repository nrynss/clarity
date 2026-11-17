package app.clarity.android.telemetry

/**
 * One analytics event. The [parameters] map is empty for a judge open: a count needs no
 * fields at all. Production logs [name] with an empty bundle through Firebase Analytics
 * (the dependency and call site are handoffs in docs/telemetry.md); JVM tests use a fake.
 *
 * Nothing here can carry a message, a number, a name, a contact or a device id — there is
 * no field for any of them.
 */
data class OpenEvent(val name: String, val parameters: Map<String, String> = emptyMap())

/**
 * The sink an open is written to. The only value that crosses this boundary is an
 * [OpenEvent] with no parameters and a day bucket. Kept as an interface so the release-only
 * gate can be pinned with a fake and so no Firebase class is needed to compile or test it.
 */
interface OpenCounter {
    fun record(day: String, event: OpenEvent)
}

/**
 * A fake counter that buckets events by day. It is the local model of the per-day count and
 * the sink the JVM tests assert against; it never leaves the process.
 */
class DailyOpenCounter : OpenCounter {
    private val counts = LinkedHashMap<String, Int>()

    override fun record(day: String, event: OpenEvent) {
        counts[day] = (counts[day] ?: 0) + 1
    }

    fun countOn(day: String): Int = counts[day] ?: 0

    fun days(): Set<String> = counts.keys.toSet()

    fun total(): Int = counts.values.sum()

    fun isEmpty(): Boolean = counts.isEmpty()
}

/** The safe default when telemetry is not wired: discards every event. */
object NoOpCounter : OpenCounter {
    override fun record(day: String, event: OpenEvent) = Unit
}

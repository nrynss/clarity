package app.clarity.android.telemetry

/**
 * Judge-visit telemetry, counts only (task T8.7).
 *
 * The one event this class emits is [OPEN_EVENT], with no parameters. Callers pass whether
 * the build is a release (`!BuildConfig.DEBUG`); a debug or test build passes false and is
 * never counted, so local runs cannot inflate the judges' number. The caller invokes this
 * once from the process-wide hook (Application.onCreate); the hook itself lives outside
 * this package and is a handoff recorded in docs/telemetry.md.
 */
object JudgeVisitTelemetry {
    /** The whole payload: an event name. No fields, no user id, no device id. */
    const val OPEN_EVENT = "judge_app_open"

    /**
     * Records one open for the judges' build and returns whether it was recorded.
     *
     * [isRelease] must come from `!BuildConfig.DEBUG`. When false this returns false and
     * does not touch [counter] at all. When true it writes exactly one parameterless event
     * bucketed under [day]. No Firebase class is referenced here: the production sink is a
     * thin Firebase Analytics adapter, and JVM tests supply a fake instead.
     */
    fun recordOpen(isRelease: Boolean, day: String, counter: OpenCounter): Boolean {
        if (!isRelease) return false
        counter.record(day, OpenEvent(OPEN_EVENT))
        return true
    }
}

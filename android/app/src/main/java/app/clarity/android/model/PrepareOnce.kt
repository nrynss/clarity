package app.clarity.android.model

/**
 * The once-per-process latch over the on-device preparation. One caller claims it, runs
 * the check/download/warm-up, and reports on finishing whether it actually prepared. A
 * run that did prepare keeps the latch, so later uses do not repeat the work; a run that
 * was skipped because the process was not in the foreground must hand the latch back,
 * because the next foreground use of the engine still has to prepare the model.
 */
class PrepareOnce {
    private var running = false
    private var done = false

    /** Claims the one run; false while a run is in flight or after one has prepared. */
    @Synchronized
    fun claim(): Boolean {
        if (running || done) return false
        running = true
        return true
    }

    /** The run ended: [ran] is true when it prepared, false when it was skipped. */
    @Synchronized
    fun finish(ran: Boolean) {
        running = false
        if (ran) done = true
    }

    /** Test-only: forget the latch, as a fresh process would. */
    @Synchronized
    internal fun reset() {
        running = false
        done = false
    }
}

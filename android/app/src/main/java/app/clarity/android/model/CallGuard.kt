package app.clarity.android.model

import kotlin.coroutines.AbstractCoroutineContextElement
import kotlin.coroutines.CoroutineContext
import kotlin.coroutines.cancellation.CancellationException

/**
 * Whether the check's screen is in the foreground, so the model stage may call the model
 * (T5.10). Android blocks a backgrounded app's network, AICore refuses its inference and the
 * cached-app freezer can stop the process mid-call, so a call started or finished while the
 * app was away says nothing about the model.
 *
 * The check's runner (`VerdictRunner`) puts one in the check's coroutine context; the stage
 * reads it from there. With none in the context (a test, a probe) every call is allowed.
 */
abstract class CallGuard : AbstractCoroutineContextElement(CallGuard) {
    companion object Key : CoroutineContext.Key<CallGuard>

    /** Whether a model call may start now: the screen showing this check is in the foreground. */
    abstract fun mayCall(): Boolean

    /** A number that grows each time the check's screen leaves the foreground. */
    abstract fun leaves(): Long
}

/**
 * The model stage stopped because the app left the foreground (T5.10): before a call, or a
 * call that timed out or failed while the app was away. It is not a model failure: no
 * `MODEL` line, no failure recorded, no back-off. The runner re-runs the check from the start
 * when the screen is back. [why] is a fixed code, never text from the message or the SDK.
 */
class ModelInterrupted(val why: String) : CancellationException("model stage interrupted: $why")

/**
 * Counts the calls of one check that could have reached the paid cloud model and had not been
 * answered on this phone, for a check that ends without a result (cancelled or interrupted,
 * T5.10): such a call may have been billed, so the daily cap counts it, once. A completed
 * check is counted from its record instead (`CloudCap.cloudCalls`). The helper puts one in its
 * check's coroutine context; the model stage marks it.
 */
class CloudCallMeter : AbstractCoroutineContextElement(CloudCallMeter) {
    companion object Key : CoroutineContext.Key<CloudCallMeter>

    private var open = 0

    /** A call that may reach the cloud has started. */
    @Synchronized
    fun started() {
        open++
    }

    /** That call was answered on this phone: it cost nothing. */
    @Synchronized
    fun answeredOnDevice() {
        if (open > 0) open--
    }

    /** Calls started that may have reached the cloud. */
    @Synchronized
    fun unanswered(): Int = open
}

package app.clarity.android.model

import app.clarity.ffi.Finalized
import app.clarity.ffi.Rejection
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Core's side of one message, as the model stage needs it. [FfiMessageCore] is the real
 * one (the FFI); tests use a fake, since the JVM unit tests cannot load the core library.
 * Every verdict comes from here: Kotlin only carries text between core and the model.
 */
interface MessageCore {
    /** Whether the engine settled the message or routed it to the model. */
    val stage: Stage

    /**
     * The prompt for the model, assembled by core on the cloud path (the message redacted),
     * which is what any call that can reach the cloud must send (`docs/verdict.md`). Null when
     * core cannot build one (over budget): then no call is made.
     */
    fun cloudPrompt(): String?

    /**
     * Core's final verdict for the raw answer: `finalize_model_verdict`. Null [raw] is no
     * answer (`finalize(None)`, the floor); a rejected answer is treated the same by core.
     */
    fun finalize(raw: String?): Finalized
}

/** The verdict for one message and the model stage's record of how it was reached. */
data class ModelDecision(val verdict: Verdict, val record: ModelRecord)

/**
 * Back-off after the model said it is busy (AICore's `BUSY` or per-app quota) or the cloud
 * said the quota is spent: no call for [initialMillis], doubling on each further busy answer
 * up to [maxMillis], reset by an answer (research/firebase.md section 1). While it lasts the
 * message keeps its floor. Any other failure does not start it.
 */
class Backoff(
    private val now: () -> Long = System::currentTimeMillis,
    private val initialMillis: Long = 30_000,
    private val maxMillis: Long = 600_000,
) {
    private var until = 0L
    private var span = 0L

    @Synchronized
    fun active(): Boolean = now() < until

    @Synchronized
    fun busy() {
        span = if (span == 0L) initialMillis else minOf(span * 2, maxMillis)
        until = now() + span
    }

    @Synchronized
    fun answered() {
        span = 0
        until = 0
    }

    companion object {
        /**
         * Whether a failure is a busy or quota answer. The SDK's PREFER_ON_DEVICE mode already
         * falls back to the cloud on an on-device failure, so on device this is seen only when
         * the cloud fails too; the class name and the SDK's message (never the user's text)
         * are what is read.
         */
        fun isBusy(e: Throwable): Boolean {
            var cause: Throwable? = e
            while (cause != null) {
                val name = cause.javaClass.simpleName
                val message = cause.message.orEmpty()
                if (name == "QuotaExceededException" ||
                    message.contains("BUSY") ||
                    message.contains("PER_APP_BATTERY_USE_QUOTA_EXCEEDED")
                ) {
                    return true
                }
                cause = cause.cause
            }
            return false
        }
    }
}

/**
 * The model stage, between `assess` and `finalize`: for a message the engine routed to the
 * model, ask [model] with core's prompt and give core the raw answer. A settled message never
 * calls the model. A missing, failed, timed-out or rejected answer is no answer, and core
 * finalizes it to the floor; an accepted one goes through core's safety invariant. Nothing
 * here reads the answer or decides a verdict.
 *
 * One more step (T5.3e): when the first try used a Nano 4 preview model ([VerdictModel.hasStableRetry])
 * and it failed on the device, timed out or was rejected by core, the message is asked once more
 * of the stable on-device model, which may itself fall back to the cloud. A Nano 4 slip then
 * costs time, not money. The retry is never made after an accepted answer, after the stable
 * model's own try, after a busy or quota answer (the quota is the app's, not the model's), or
 * when no time is left. The whole message shares one budget, [timeoutMillis]: the first try
 * gets all of it less [retryReserveMillis], which the stable try is certain of.
 */
class ModelStage(
    private val model: () -> VerdictModel?,
    private val timeoutMillis: Long = DEFAULT_TIMEOUT_MILLIS,
    private val backoff: Backoff = Backoff(),
    private val clock: () -> Long = System::currentTimeMillis,
    private val retryReserveMillis: Long = RETRY_RESERVE_MILLIS,
) {
    /** One call's end: a reply, or why there is none, its safe cause, and how long it took. */
    private class Attempt(val reply: ModelReply?, val failure: String?, val cause: String?, val busy: Boolean, val millis: Long)

    suspend fun decide(core: MessageCore): ModelDecision {
        if (core.stage != Stage.NEEDS_MODEL) return floor(core, ModelRecord.NOT_NEEDED)
        val prompt = core.cloudPrompt() ?: return floor(core, ModelRecord(ModelOutcome.NO_PROMPT))
        val m = model() ?: return floor(core, ModelRecord(ModelOutcome.NO_MODEL))
        if (backoff.active()) return floor(core, ModelRecord(ModelOutcome.BACKING_OFF))

        val started = clock()
        val retryable = within(timeoutMillis) { m.hasStableRetry() } ?: false
        val firstBudget =
            if (retryable) (timeoutMillis - retryReserveMillis).coerceAtLeast(timeoutMillis / 2) else timeoutMillis
        val first = attempt(firstBudget) { m.ask(prompt) }
        val firstJudged = judge(core, first)
        if (!retryable || firstJudged.accepted || first.busy) return decision(core, first, firstJudged, started, null)

        val left = timeoutMillis - (clock() - started)
        if (left <= 0) return decision(core, first, firstJudged, started, null)
        val second = attempt(left) { m.askStable(prompt) }
        val secondJudged = judge(core, second)
        val firstTry = FirstTry(first.reply?.model ?: AnsweringModel.NONE, firstJudged.outcome, firstJudged.rejection, first.failure, first.millis, first.cause)
        return decision(core, second, secondJudged, started, firstTry)
    }

    /** Core's judgement of one attempt's raw text: what the outcome was and whether it was accepted. */
    private class Judged(val finalized: Finalized?, val outcome: ModelOutcome) {
        val accepted: Boolean get() = finalized?.answer != null
        val rejection: Rejection? get() = finalized?.rejection
    }

    private fun judge(core: MessageCore, a: Attempt): Judged {
        val reply = a.reply ?: return Judged(null, ModelOutcome.NO_ANSWER)
        // The raw text goes to core as it came, empty or not: core decides what it is. A reply
        // with no text at all is no answer (core's finalize(None)).
        val finalized = core.finalize(reply.text)
        val outcome =
            when {
                finalized.answer != null -> ModelOutcome.ACCEPTED
                reply.text == null -> ModelOutcome.NO_ANSWER
                else -> ModelOutcome.REJECTED
            }
        return Judged(finalized, outcome)
    }

    private fun decision(core: MessageCore, last: Attempt, judged: Judged, started: Long, retry: FirstTry?): ModelDecision {
        val millis = clock() - started
        val reply = last.reply
        val finalized = judged.finalized
        if (reply == null || finalized == null) {
            return floor(core, ModelRecord(ModelOutcome.NO_ANSWER, failure = last.failure, cause = last.cause, millis = millis, retry = retry))
        }
        return ModelDecision(
            finalized.verdict,
            ModelRecord(judged.outcome, reply.path, finalized.rejection, reply.usage, millis = millis, model = reply.model, retry = retry),
        )
    }

    private suspend fun attempt(budget: Long, call: suspend () -> ModelReply): Attempt {
        val t0 = clock()
        var failure: String? = null
        var cause: String? = null
        var busy = false
        val reply: ModelReply? =
            try {
                withTimeoutOrNull(budget) { call() }.also {
                    if (it == null) {
                        failure = "Timeout"
                        cause = "Timeout"
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                failure = e.javaClass.simpleName
                // The wrapper's class alone (often UnknownException) names no real cause. T5.3f:
                // walk the chain and keep only class names and machine reason codes, never text.
                cause = FailureCause.describe(e)
                if (Backoff.isBusy(e)) {
                    busy = true
                    backoff.busy()
                }
                null
            }
        if (reply != null) backoff.answered()
        return Attempt(reply, failure, cause, busy, clock() - t0)
    }

    private suspend fun <T> within(budget: Long, block: suspend () -> T): T? =
        try {
            withTimeoutOrNull(budget) { block() }
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            null
        }

    private fun floor(core: MessageCore, record: ModelRecord) = ModelDecision(core.finalize(null).verdict, record)

    companion object {
        /**
         * The whole message's budget in a release build (T5.3e): 90 s. Measured on the Pixel 9 Pro
         * (CPU only, 21 cases): Nano 4 Fast's slowest answer 41.9 s, the stable retry at most
         * 14.1 s, so the worst case seen is about 56 s; 90 s leaves a margin of more than half.
         */
        const val DEFAULT_TIMEOUT_MILLIS = 90_000L

        /**
         * Time kept back for the stable retry (the slowest seen was 14.1 s), so a slow first try
         * cannot spend all of the budget; the first try keeps 65 s, over Fast's measured 41.9 s.
         */
        const val RETRY_RESERVE_MILLIS = 25_000L
    }
}

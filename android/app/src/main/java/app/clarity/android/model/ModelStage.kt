package app.clarity.android.model

import app.clarity.ffi.Finalized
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
 */
class ModelStage(
    private val model: () -> VerdictModel?,
    private val timeoutMillis: Long = DEFAULT_TIMEOUT_MILLIS,
    private val backoff: Backoff = Backoff(),
    private val clock: () -> Long = System::currentTimeMillis,
) {
    suspend fun decide(core: MessageCore): ModelDecision {
        if (core.stage != Stage.NEEDS_MODEL) return floor(core, ModelRecord.NOT_NEEDED)
        val prompt = core.cloudPrompt() ?: return floor(core, ModelRecord(ModelOutcome.NO_PROMPT))
        val m = model() ?: return floor(core, ModelRecord(ModelOutcome.NO_MODEL))
        if (backoff.active()) return floor(core, ModelRecord(ModelOutcome.BACKING_OFF))

        val started = clock()
        var failure: String? = null
        val reply: ModelReply? =
            try {
                withTimeoutOrNull(timeoutMillis) { m.ask(prompt) }.also { if (it == null) failure = "Timeout" }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                failure = e.javaClass.simpleName
                if (Backoff.isBusy(e)) backoff.busy()
                null
            }
        val millis = clock() - started
        if (reply == null) {
            return floor(core, ModelRecord(ModelOutcome.NO_ANSWER, failure = failure, millis = millis))
        }
        backoff.answered()

        // The answer text goes to core as it came, empty or not: core decides what it is. A reply
        // with no text at all is no answer (core's finalize(None)).
        val finalized = core.finalize(reply.text)
        val outcome =
            when {
                finalized.answer != null -> ModelOutcome.ACCEPTED
                reply.text == null -> ModelOutcome.NO_ANSWER
                else -> ModelOutcome.REJECTED
            }
        return ModelDecision(
            finalized.verdict,
            ModelRecord(outcome, reply.path, finalized.rejection, reply.usage, millis = millis, form = reply.form),
        )
    }

    private fun floor(core: MessageCore, record: ModelRecord) = ModelDecision(core.finalize(null).verdict, record)

    companion object {
        /** Long enough for a cold on-device answer or a cloud answer with LOW thinking. */
        const val DEFAULT_TIMEOUT_MILLIS = 30_000L
    }
}

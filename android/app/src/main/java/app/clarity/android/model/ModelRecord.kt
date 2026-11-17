package app.clarity.android.model

import app.clarity.ffi.Rejection
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import java.util.Locale

/**
 * Which path answered a model call: the on-device model, the cloud model, or nothing (the
 * model was not asked, or no answer came back). [ON_DEVICE] and [CLOUD] are the SDK's
 * `inferenceSource` (`ON_DEVICE`, `IN_CLOUD`); the app's record is the only evidence of the
 * device path, since Firebase's monitoring shows cloud calls only.
 */
enum class AnswerPath { ON_DEVICE, CLOUD, NONE }

/**
 * Which model answered: one of the on-device models, the cloud model, or none. [logName] is what
 * the `MODEL` line prints. [NANO_V3] is the SDK's stable on-device option, which on the target
 * phones (Pixel 9 Pro) AICore reports as `nano-v3`; the preview options are Nano 4 "Fast" and
 * "Full" (T5.3e).
 */
enum class AnsweringModel(val logName: String) {
    NANO_V4_FAST("nano-v4-fast"),
    NANO_V4_FULL("nano-v4-full"),
    NANO_V3("nano-v3"),
    CLOUD("cloud"),
    NONE("-"),
    ;

    /** Whether this is a Nano 4 preview model, the kind a stable retry backs up. */
    val isPreview: Boolean
        get() = this == NANO_V4_FAST || this == NANO_V4_FULL
}

/**
 * Token counts the SDK reported for one call (`usageMetadata`). [output] is the answer,
 * [thoughts] the cloud model's thinking; both are billed as output in the cloud.
 */
data class TokenUsage(val prompt: Int, val output: Int, val thoughts: Int) {
    /**
     * The call's cost at the cloud model's list price ([ModelConfig.CLOUD_PRICE_IN_PER_M],
     * [ModelConfig.CLOUD_PRICE_OUT_PER_M]), for the log only. An on-device answer costs nothing.
     */
    fun cloudCostUsd(): Double =
        (prompt * ModelConfig.CLOUD_PRICE_IN_PER_M + (output + thoughts) * ModelConfig.CLOUD_PRICE_OUT_PER_M) / 1_000_000.0
}

/**
 * What a model call returned: the raw answer text exactly as the SDK gave it (never a
 * decoded object; core parses it), the path that answered, and the token counts when the
 * SDK reported them. [text] is null when the response carried no text at all. [model] names the
 * model that answered; by default the cloud for [AnswerPath.CLOUD] and none otherwise.
 */
data class ModelReply(
    val text: String?,
    val path: AnswerPath,
    val usage: TokenUsage?,
    val model: AnsweringModel = if (path == AnswerPath.CLOUD) AnsweringModel.CLOUD else AnsweringModel.NONE,
)

/**
 * An observer of each raw reply, before core sees it. Only the debug build installs one (the
 * raw-answer capture in `src/debug/`, T5.3b); release has none, and nothing in `main/` reads
 * the reply's text for itself.
 */
fun interface ReplyTap {
    fun replied(reply: ModelReply)
}

/**
 * The model behind the verdict call: one prompt in, one raw reply out. A fake in tests.
 *
 * [ask] is the first try. When [hasStableRetry] is true the first try is a Nano 4 preview model
 * that does not fall back to the cloud, so the stage may ask once more with [askStable], the
 * stable on-device model (which may then fall back to the cloud, as the SDK does). A model
 * with no preview model has no retry.
 */
interface VerdictModel {
    suspend fun ask(prompt: String): ModelReply

    suspend fun hasStableRetry(): Boolean = false

    suspend fun askStable(prompt: String): ModelReply = ask(prompt)
}

/** What happened at the model stage for one message. */
enum class ModelOutcome {
    /** The engine settled the message; the model was never called. */
    NOT_NEEDED,

    /** No model in this build (no Firebase client values): the floor stands. */
    NO_MODEL,

    /** Core could not build a prompt (over budget): no call, the floor stands. */
    NO_PROMPT,

    /** A recent BUSY or quota answer: no call during the back-off, the floor stands. */
    BACKING_OFF,

    /** The call failed (an exception) or timed out: no answer, the floor stands. */
    NO_ANSWER,

    /** An answer came back and core rejected it: treated as no answer, the floor stands. */
    REJECTED,

    /** An answer came back and core accepted it; core's invariant decided the verdict. */
    ACCEPTED,
}

/**
 * What the first, Nano 4 try came to when the stage asked the stable model once more (T5.3e):
 * which model, how it ended and how long it took. [failure] is its exception's class name and
 * [cause] its safe cause chain; neither holds text.
 */
data class FirstTry(
    val model: AnsweringModel,
    val outcome: ModelOutcome,
    val rejection: Rejection?,
    val failure: String?,
    val millis: Long,
    val cause: String? = null,
)

/**
 * The model stage's record, carried next to the verdict ([app.clarity.android.intake.IntakeResult])
 * so the verdict screen (T5.4) and the video can show which path answered. Never holds text
 * from the message or the answer: [failure] is an exception's class name, [cause] the safe cause
 * chain from [FailureCause] (class names and machine reason codes only), [rejection] core's kind.
 * Neither is ever shown on the verdict screen; both are for the log.
 */
data class ModelRecord(
    val outcome: ModelOutcome,
    val path: AnswerPath = AnswerPath.NONE,
    val rejection: Rejection? = null,
    val usage: TokenUsage? = null,
    val failure: String? = null,
    /** Why the call failed, from [FailureCause.describe]; null when no call failed. */
    val cause: String? = null,
    val millis: Long = 0,
    /** The model that answered ([AnsweringModel.NONE] when none did). */
    val model: AnsweringModel = AnsweringModel.NONE,
    /** Set when the first try failed or was rejected and the stable model was asked once more. */
    val retry: FirstTry? = null,
) {
    /** Whether a model call was sent. */
    val asked: Boolean
        get() = outcome == ModelOutcome.NO_ANSWER || outcome == ModelOutcome.REJECTED || outcome == ModelOutcome.ACCEPTED

    companion object {
        val NOT_NEEDED = ModelRecord(ModelOutcome.NOT_NEEDED)
    }
}

/**
 * The model stage's log line for one message: the stage, the floor and final verdict, the
 * path, the answering model, whether a stable retry happened, the outcome and the token counts
 * with the cloud cost. A failed call also names its cause ([cause], [FirstTry.cause]), which is
 * class names and machine reason codes only. No message or answer text, URL, host, project id,
 * account, token or credential.
 */
fun ModelRecord.logLine(stage: Stage, floor: Verdict, verdict: Verdict): String {
    val u = usage
    val tokens =
        if (u == null) {
            "tokens=-"
        } else {
            val cost = if (path == AnswerPath.CLOUD) "%.6f".format(Locale.ROOT, u.cloudCostUsd()) else "0"
            "prompt_tokens=${u.prompt} output_tokens=${u.output} thought_tokens=${u.thoughts} cost_usd=$cost"
        }
    val r = retry
    val retryText =
        if (r == null) {
            "stable_retry=no"
        } else {
            "stable_retry=yes first_model=${r.model.logName} first_outcome=${r.outcome} " +
                "first_rejection=${r.rejection ?: "-"} first_failure=${r.failure ?: "-"} " +
                "first_cause=${r.cause ?: "-"} first_ms=${r.millis}"
        }
    return "MODEL stage=$stage floor=$floor final=$verdict path=$path outcome=$outcome " +
        "model=${model.logName} rejection=${rejection ?: "-"} failure=${failure ?: "-"} " +
        "cause=${cause ?: "-"} ms=$millis $retryText $tokens"
}

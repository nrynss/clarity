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
 * How the answer text core sees was made. [TEXT]: the model's own text, exactly as the SDK
 * gave it. [OBJECT]: the on-device structured output, the object ML Kit decoded re-serialised
 * to the verdict JSON ([DeviceVerdict.answerJson]); core parses and checks it the same way.
 */
enum class AnswerForm { TEXT, OBJECT }

/**
 * What a model call returned: the answer text for core (see [form]), the path that answered,
 * and the token counts when the SDK reported them. [text] is null when the response carried
 * no text at all (or, for [AnswerForm.OBJECT], no object).
 */
data class ModelReply(val text: String?, val path: AnswerPath, val usage: TokenUsage?, val form: AnswerForm = AnswerForm.TEXT)

/**
 * An observer of each raw reply, before core sees it. Only the debug build installs one (the
 * raw-answer capture in `src/debug/`, T5.3b); release has none, and nothing in `main/` reads
 * the reply's text for itself.
 */
fun interface ReplyTap {
    fun replied(reply: ModelReply)
}

/** The model behind the verdict call: one prompt in, one raw reply out. A fake in tests. */
fun interface VerdictModel {
    suspend fun ask(prompt: String): ModelReply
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
 * The model stage's record, carried next to the verdict ([app.clarity.android.intake.IntakeResult])
 * so the verdict screen (T5.4) and the video can show which path answered. Never holds text
 * from the message or the answer: [failure] is an exception's class name, [rejection] core's
 * kind.
 */
data class ModelRecord(
    val outcome: ModelOutcome,
    val path: AnswerPath = AnswerPath.NONE,
    val rejection: Rejection? = null,
    val usage: TokenUsage? = null,
    val failure: String? = null,
    val millis: Long = 0,
    val form: AnswerForm? = null,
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
 * path, the outcome and the token counts with the cloud cost. No message or answer text.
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
    return "MODEL stage=$stage floor=$floor final=$verdict path=$path outcome=$outcome " +
        "rejection=${rejection ?: "-"} failure=${failure ?: "-"} answer=${form ?: "-"} ms=$millis $tokens"
}

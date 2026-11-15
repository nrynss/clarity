package app.clarity.android.intake

import app.clarity.ffi.Allowlist
import app.clarity.ffi.Reason
import app.clarity.ffi.Stage
import app.clarity.ffi.Verdict
import app.clarity.ffi.assess

/** What the engine said about one message. [text] is the normalised message it judged. */
data class IntakeResult(
    val source: IntakeSource,
    val text: String,
    val floor: Verdict,
    val verdict: Verdict,
    val stage: Stage,
    val reason: Reason,
    val families: List<String>,
)

/** The engine behind intake: text in, verdict out. A fake stands in for it in tests. */
fun interface TextEngine {
    fun judge(source: IntakeSource, text: String): IntakeResult
}

/**
 * The core through the FFI, the same calls [app.clarity.android.CoreBridge] makes (its
 * `probe` is fixed to one synthetic message, so it cannot take a text). No definitions
 * pack yet (T5.6) and an empty allowlist (T5.5); no model answer (T5.3), so a message the
 * engine routes to the model finalizes to its floor. The safety invariant is applied in
 * the core by `finalize`; nothing here can move a verdict towards REAL.
 */
object CoreTextEngine : TextEngine {
    override fun judge(source: IntakeSource, text: String): IntakeResult {
        Allowlist.fromJson("""{"senders":[],"contacts":[]}""").use { allowlist ->
            assess(null, allowlist, text, null).use { assessment ->
                return IntakeResult(
                    source = source,
                    text = text,
                    floor = assessment.floor(),
                    verdict = assessment.finalize(null),
                    stage = assessment.stage(),
                    reason = assessment.reason(),
                    families = assessment.hits().map { it.family },
                )
            }
        }
    }
}

package app.clarity.android.model

import app.clarity.ffi.Assessment
import app.clarity.ffi.ClarityPromptException
import app.clarity.ffi.CompiledDefinitions
import app.clarity.ffi.Finalized
import app.clarity.ffi.InferencePath
import app.clarity.ffi.Lang
import app.clarity.ffi.Stage
import app.clarity.ffi.assemblePrompt
import app.clarity.ffi.finalizeModelVerdict

/**
 * [MessageCore] over the FFI, for one assessed message. The prompt is always assembled on
 * [InferencePath.CLOUD] (redacted): PREFER_ON_DEVICE picks the path only at call time and
 * sends the same prompt either way (`docs/verdict.md`, "On-device or cloud"). The answer is
 * checked and finalized by `finalize_model_verdict`, with the prompt's language.
 */
class FfiMessageCore(
    private val defs: CompiledDefinitions?,
    private val assessment: Assessment,
    private val text: String,
) : MessageCore {
    private var lang: Lang = Lang.EN

    override val stage: Stage
        get() = assessment.stage()

    override fun cloudPrompt(): String? =
        try {
            assemblePrompt(defs, assessment, text, InferencePath.CLOUD).also { lang = it.lang }.text
        } catch (e: ClarityPromptException) {
            null
        }

    override fun finalize(raw: String?): Finalized = finalizeModelVerdict(assessment, raw, defs, lang)
}

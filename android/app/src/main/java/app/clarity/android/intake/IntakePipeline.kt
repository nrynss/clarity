package app.clarity.android.intake

import java.io.IOException

/** Reads the text out of one shared image (on-device OCR in the app, a fake in tests). */
fun interface ImageTextReader {
    suspend fun read(uri: String): String
}

sealed interface IntakeOutcome {
    data class Judged(val result: IntakeResult) : IntakeOutcome

    /** The input held no text to judge (an empty paste, a screenshot OCR found nothing in). */
    data object NoText : IntakeOutcome

    data object Unsupported : IntakeOutcome

    /** An image could not be opened or read; nothing was judged. */
    data class Unreadable(val cause: String) : IntakeOutcome
}

/** Every intake path ends here: input to plain text, text to the engine, engine to outcome. */
class IntakePipeline(private val reader: ImageTextReader, private val engine: TextEngine) {
    suspend fun run(input: IntakeInput): IntakeOutcome =
        when (input) {
            is IntakeInput.Text -> judge(IntakeSource.SHARED_TEXT, input.text)
            is IntakeInput.Images -> images(input)
            is IntakeInput.Rejected ->
                if (input.why == Rejection.EMPTY) IntakeOutcome.NoText else IntakeOutcome.Unsupported
        }

    /** Text typed or pasted by the user: [IntakeSource.PASTE] or [IntakeSource.DEBRIEF]. */
    fun typed(source: IntakeSource, raw: String): IntakeOutcome = judge(source, raw)

    private suspend fun images(input: IntakeInput.Images): IntakeOutcome {
        val pieces = mutableListOf<String>()
        if (input.caption.isNotEmpty()) pieces += input.caption
        for (uri in input.uris) {
            val read =
                try {
                    reader.read(uri)
                } catch (e: IOException) {
                    return IntakeOutcome.Unreadable(e.javaClass.simpleName)
                } catch (e: RuntimeException) {
                    return IntakeOutcome.Unreadable(e.javaClass.simpleName)
                }
            pieces += read
        }
        return judge(IntakeSource.SHARED_IMAGE, pieces.joinToString("\n\n"))
    }

    private fun judge(source: IntakeSource, raw: String): IntakeOutcome {
        val text = TextNormaliser.normalise(raw)
        if (text.isEmpty()) return IntakeOutcome.NoText
        return IntakeOutcome.Judged(engine.judge(source, text))
    }
}

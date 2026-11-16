package app.clarity.android.intake

import java.io.IOException
import kotlinx.coroutines.runBlocking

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

    /** The check itself failed (an exception's class name, never text); nothing was judged. */
    data class Failed(val cause: String) : IntakeOutcome
}

/** Every intake path ends here: input to plain text, text to the engine, engine to outcome. */
class IntakePipeline(private val reader: ImageTextReader, private val engine: TextEngine) {
    /**
     * A share: text or screenshots, with no sender (the share sheet carries none). [onFloor] is
     * called once, before the model is asked, when the engine routes the message to the model.
     */
    suspend fun run(input: IntakeInput, onFloor: (Provisional) -> Unit = {}): IntakeOutcome =
        when (input) {
            is IntakeInput.Text -> judge(IntakeSource.SHARED_TEXT, input.text, null, onFloor)
            is IntakeInput.Images -> images(input, onFloor)
            is IntakeInput.Rejected ->
                if (input.why == Rejection.EMPTY) IntakeOutcome.NoText else IntakeOutcome.Unsupported
        }

    /**
     * Text typed or pasted by the user: [IntakeSource.PASTE] or [IntakeSource.DEBRIEF], with the
     * From the user typed as [sender] (null or blank when none). Suspends while the model stage
     * runs (bounded by its timeout); nothing blocks a thread.
     */
    suspend fun typed(
        source: IntakeSource,
        raw: String,
        sender: String?,
        onFloor: (Provisional) -> Unit = {},
    ): IntakeOutcome = judge(source, raw, sender, onFloor)

    /**
     * The pre-T5.4 blocking form, kept for one caller only: `model/ModelStageTest` (outside
     * T5.4's owns) calls `typed(source, raw)` from a plain test function. The app never calls
     * it; every app path uses the suspending [typed] above. When that test wraps its call in
     * `runBlocking`, delete this bridge.
     */
    fun typed(source: IntakeSource, raw: String): IntakeOutcome = runBlocking { typed(source, raw, null) }

    private suspend fun images(input: IntakeInput.Images, onFloor: (Provisional) -> Unit): IntakeOutcome {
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
        return judge(IntakeSource.SHARED_IMAGE, pieces.joinToString("\n\n"), null, onFloor)
    }

    private suspend fun judge(
        source: IntakeSource,
        raw: String,
        sender: String?,
        onFloor: (Provisional) -> Unit,
    ): IntakeOutcome {
        val text = TextNormaliser.normalise(raw)
        if (text.isEmpty()) return IntakeOutcome.NoText
        return IntakeOutcome.Judged(engine.check(source, text, cleanSender(sender), onFloor))
    }
}

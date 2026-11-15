package app.clarity.android.intake

/** Where a message came from. Logged and shown; never part of the text the engine sees. */
enum class IntakeSource(val label: String) {
    SHARED_TEXT("share-text"),
    SHARED_IMAGE("share-image"),
    PASTE("paste"),
    DEBRIEF("debrief"),
}

/**
 * The parts of a share intent the intake cares about, as plain values so the mapping is
 * testable on the JVM. [streams] are content URIs as strings, granted by the sender.
 */
data class IntakeRequest(
    val action: String?,
    val mimeType: String?,
    val text: CharSequence?,
    val streams: List<String>,
)

enum class Rejection { EMPTY, UNSUPPORTED }

/** What a share intent turned into, before any OCR or engine work. */
sealed interface IntakeInput {
    data class Text(val text: String) : IntakeInput

    /** One or more screenshots; [caption] is the text sent along with them, if any. */
    data class Images(val uris: List<String>, val caption: String) : IntakeInput

    data class Rejected(val why: Rejection) : IntakeInput
}

object IntakeParser {
    const val ACTION_SEND = "android.intent.action.SEND"
    const val ACTION_SEND_MULTIPLE = "android.intent.action.SEND_MULTIPLE"

    /** More screenshots than this are not read: OCR cost and the engine's input both grow. */
    const val MAX_IMAGES = 5

    fun parse(request: IntakeRequest): IntakeInput {
        val mime = request.mimeType?.substringBefore(';')?.trim()?.lowercase().orEmpty()
        return when (request.action) {
            ACTION_SEND ->
                when {
                    mime == "text/plain" -> {
                        val text = TextNormaliser.normalise(request.text?.toString().orEmpty())
                        if (text.isEmpty()) IntakeInput.Rejected(Rejection.EMPTY) else IntakeInput.Text(text)
                    }
                    mime.startsWith("image/") -> images(request, request.streams.take(1))
                    else -> IntakeInput.Rejected(Rejection.UNSUPPORTED)
                }
            ACTION_SEND_MULTIPLE ->
                if (mime.startsWith("image/")) {
                    images(request, request.streams.take(MAX_IMAGES))
                } else {
                    IntakeInput.Rejected(Rejection.UNSUPPORTED)
                }
            else -> IntakeInput.Rejected(Rejection.UNSUPPORTED)
        }
    }

    private fun images(request: IntakeRequest, uris: List<String>): IntakeInput {
        val usable = uris.filter { it.isNotBlank() }
        if (usable.isEmpty()) return IntakeInput.Rejected(Rejection.EMPTY)
        return IntakeInput.Images(usable, TextNormaliser.normalise(request.text?.toString().orEmpty()))
    }
}

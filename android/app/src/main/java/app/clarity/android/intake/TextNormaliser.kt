package app.clarity.android.intake

/**
 * What every intake path does to text before the engine sees it: one newline style, no
 * invisible characters, no ragged whitespace. Chat apps and OCR both add noise that would
 * otherwise defeat a plain match, and none of it carries meaning.
 */
object TextNormaliser {
    /** A cap on what reaches the engine; a share can carry a whole chat export. */
    const val MAX_CHARS = 8000

    private val invisible = Regex("[\\u200B-\\u200F\\u202A-\\u202E\\u2060\\u2066-\\u2069\\uFEFF\\u00AD]")
    private val spaces = Regex("[ \\t\\u00A0\\u2000-\\u200A\\u202F\\u205F\\u3000]+")
    private val blankRuns = Regex("\\n{3,}")

    fun normalise(raw: String): String {
        val cleaned =
            raw.replace("\r\n", "\n")
                .replace('\r', '\n')
                .replace(invisible, "")
                .replace(spaces, " ")
        val lines = cleaned.split('\n').joinToString("\n") { it.trim() }
        return lines.replace(blankRuns, "\n\n").trim().take(MAX_CHARS).trim()
    }
}
